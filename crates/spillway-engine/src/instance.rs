//! The instance of a project's application that a runner starts for its end-to-end tests
//! (`specs/spec-runner-e2e.md`): built like a workspace (same variables, names, posture audit and
//! cleanup), on a network of its own, without a route, and removed with its run.
//!
//! Only a run whose request says it is end-to-end ([`RunKind`]) gets one, and its tests need the
//! image the project declares ([`test_image`]).
//!
//! The runner gives the rest through [`Host`]: the operator's approval of the commands, their
//! execution and the record on disk. It calls [`remove`] whatever [`start`] answers, and again for
//! every recorded instance whose run is gone.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;

use crate::posture::MountRules;
use crate::workspace::{self, AuditReport, CleanupReport, Scope};
use crate::{
    AddedCapability, ContainerEngine, ContainerName, ContainerState, EngineError, ImageRef, Labels,
    NetworkName, NetworkSpec, ObjectKind, ResourceLimits, Selector, WorkspaceNames, LABEL_RUN,
    LABEL_WORKSPACE,
};

/// What every instance slug starts with.
const SLUG_PREFIX: &str = "run-";

/// What the request of a run says it is. Never guessed from its argv.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunKind {
    /// An ordinary run; also what a request without a kind is.
    #[default]
    Command,
    /// A run of the project's end-to-end tests.
    EndToEnd,
}

impl RunKind {
    /// The kind named in a request: `command` or `e2e`. `None`: not a kind, refuse the request.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "command" => Some(Self::Command),
            "e2e" => Some(Self::EndToEnd),
            _ => None,
        }
    }
}

/// The image of the test container of an end-to-end run, from the project's `runs.image`. The
/// runner asks for it before it creates anything. The message of the error is for the run's report.
pub fn test_image(declared: Option<&str>) -> Result<ImageRef, EngineError> {
    let refused = |why: &str| {
        EngineError::InvalidSpec(format!(
            "no end-to-end run: {why}. Declare runs.image in .spillway/project.toml as \
             registry/path[:tag]@sha256:digest"
        ))
    };
    let declared =
        declared.ok_or_else(|| refused("the project declares no image for its tests"))?;
    ImageRef::new(declared)
        .ok()
        .filter(ImageRef::is_pinned)
        .ok_or_else(|| refused("the image of the tests is not pinned by a digest"))
}

/// The declared commands an instance needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Up,
    Down,
}

/// What the runner does for an instance. Errors are messages for the run's report.
#[async_trait]
pub trait Host: Send + Sync {
    /// Whether the operator approved exactly this argv for this command of the project, with the
    /// files of the checkout that its approval covers as they are now, on this runner. An approval
    /// given elsewhere does not count.
    fn approved(&self, command: Command, argv: &[String]) -> Result<(), String>;

    /// Write on disk that the instance exists, so that it is removed even after a crash.
    fn record(&self, instance: &Instance) -> Result<(), String>;

    /// Nothing of the instance is left in the engine: delete its checkout, then that record.
    fn forget(&self, instance: &Instance) -> Result<(), String>;

    /// Run the argv from the instance's checkout: no shell, a cleared environment with these
    /// variables, a time limit. An exit status other than 0 is an error.
    async fn run(&self, argv: &[String], variables: &[(&str, String)]) -> Result<(), String>;
}

/// The names of one instance, all derived from the task of its run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    names: WorkspaceNames,
    network: NetworkName,
}

impl Instance {
    /// The instance of a task, `run-<task>`. `taken`: every workspace and instance known on the
    /// environment; a slug that could be confused with one of them is refused.
    pub fn new(task: &str, taken: &[WorkspaceNames]) -> Result<Self, EngineError> {
        let instance = Self::recorded(&format!("{SLUG_PREFIX}{task}"))?;
        let slug = instance.names.slug();
        let web = |s: &str| format!("{s}-web");
        if taken
            .iter()
            .map(WorkspaceNames::slug)
            .any(|other| other == slug || other == web(slug) || slug == web(other))
        {
            return Err(EngineError::Conflict(format!("the slug {slug} is taken")));
        }
        Ok(instance)
    }

    /// The instance of a record. Refuses a slug that is not an instance's: a damaged record never
    /// leads to the removal of a workspace.
    pub fn recorded(slug: &str) -> Result<Self, EngineError> {
        if !slug
            .strip_prefix(SLUG_PREFIX)
            .is_some_and(|task| !task.is_empty())
        {
            return Err(EngineError::InvalidSpec(format!(
                "an instance slug starts with {SLUG_PREFIX}"
            )));
        }
        let names = WorkspaceNames::new(slug)?;
        let network = NetworkName::new(format!("{}-edge", names.prefix()))?;
        Ok(Self { names, network })
    }

    pub fn names(&self) -> &WorkspaceNames {
        &self.names
    }

    pub fn task(&self) -> &str {
        &self.names.slug()[SLUG_PREFIX.len()..]
    }

    /// The instance's own network: its `SPILLWAY_EDGE_NETWORK`.
    pub fn network(&self) -> &NetworkName {
        &self.network
    }

    /// The address `up` and the tests are given, reachable on the instance's network only.
    pub fn url(&self) -> String {
        format!("http://{}", self.names.web_alias().as_str())
    }

    /// The variables of `up`, `down` and the tests.
    pub fn variables(
        &self,
        environment: &str,
        limits: &ResourceLimits,
    ) -> Vec<(&'static str, String)> {
        let host = self.names.web_alias().as_str().to_string();
        let capabilities: Vec<&str> = AddedCapability::ALL
            .iter()
            .map(|c| c.as_str().trim_start_matches("CAP_"))
            .collect();
        vec![
            ("SPILLWAY_WORKSPACE_SLUG", self.names.slug().to_string()),
            ("SPILLWAY_WORKSPACE_NAME", self.names.prefix().to_string()),
            ("SPILLWAY_WORKSPACE_HOST", host),
            ("SPILLWAY_WORKSPACE_URL", self.url()),
            ("SPILLWAY_ENV_NAME", environment.to_string()),
            ("SPILLWAY_EDGE_NETWORK", self.network.as_str().to_string()),
            ("SPILLWAY_CONTAINER_CPUS", limits.cpus().to_string()),
            ("SPILLWAY_CONTAINER_MEMORY", memory(limits.memory_bytes())),
            ("SPILLWAY_CONTAINER_PIDS", limits.pids().to_string()),
            ("SPILLWAY_CONTAINER_CAPABILITIES", capabilities.join(" ")),
        ]
    }

    /// The instance's network takes the place of the shared one: the audit looks at who is on it,
    /// and the cleanup leaves it to [`remove`].
    fn scope(&self, others: &[WorkspaceNames]) -> Result<Scope, EngineError> {
        Scope::new(self.names.clone(), others, self.network.clone())
    }
}

/// `<n>g`, `<n>m` or `<n>k`: the largest unit that is exact.
fn memory(bytes: u64) -> String {
    for (shift, unit) in [(30, 'g'), (20, 'm')] {
        if bytes.is_multiple_of(1 << shift) {
            return format!("{}{unit}", bytes >> shift);
        }
    }
    format!("{}k", bytes >> 10)
}

/// What the runner read for one instance, from the checkout of the submitted commit and from its
/// own settings.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    /// The runner's name; empty: `local`.
    pub environment: &'a str,
    /// The argv of `workspace.up`.
    pub up: &'a [String],
    /// The argv of `workspace.down`; `None` also when the checkout is gone.
    pub down: Option<&'a [String]>,
    /// The applicable limits of each container.
    pub limits: &'a ResourceLimits,
}

impl Plan<'_> {
    fn environment(&self) -> &str {
        if self.environment.is_empty() {
            "local"
        } else {
            self.environment
        }
    }
}

/// Why an instance did not start.
#[derive(Debug, Clone, PartialEq)]
pub enum StartError {
    /// A command was never approved on this runner, or has changed. Nothing was created.
    NotApproved(String),
    /// The record could not be written. Nothing was created.
    Record(String),
    Engine(EngineError),
    /// The audit found a violation: the containers at fault are stopped.
    Posture(Box<AuditReport>),
    /// `workspace.up` failed.
    Up(String),
    /// No running container answers to the web alias on the instance's network.
    NotServed,
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotApproved(why) | Self::Record(why) | Self::Up(why) => f.write_str(why),
            Self::Engine(error) => error.fmt(f),
            Self::Posture(report) => {
                f.write_str(&report.error_message().unwrap_or_default())?;
                for (name, _) in &report.stop_failures {
                    write!(f, "; {name} could not be stopped and may still run")?;
                }
                Ok(())
            }
            Self::NotServed => write!(
                f,
                "no running container of the instance serves the web entry point on its network \
                 (SPILLWAY_EDGE_NETWORK)"
            ),
        }
    }
}

impl std::error::Error for StartError {}

/// Start the instance: approval, record, network, `workspace.up`, posture audit (also when `up`
/// failed), web entry point. The report holds the warnings. Whatever the answer, the caller ends
/// with [`remove`].
///
/// `others`: every other workspace and instance of the environment. `mounts`: what the containers
/// may not mount, at least what a dev environment protects, the runner's own folders included.
pub async fn start(
    engine: &dyn ContainerEngine,
    host: &dyn Host,
    instance: &Instance,
    plan: Plan<'_>,
    others: &[WorkspaceNames],
    mounts: &MountRules,
    stop_grace: Duration,
) -> Result<AuditReport, StartError> {
    // `down` too: nothing is started that the project's own command could not stop.
    if let Some(down) = plan.down {
        host.approved(Command::Down, down)
            .map_err(StartError::NotApproved)?;
    }
    host.approved(Command::Up, plan.up)
        .map_err(StartError::NotApproved)?;
    let scope = instance.scope(others).map_err(StartError::Engine)?;
    engine.capabilities().await.map_err(StartError::Engine)?;
    let labels = Labels::new(ObjectKind::Run, plan.environment())
        .and_then(|l| l.with(LABEL_WORKSPACE, instance.names.slug()))
        .and_then(|l| l.with(LABEL_RUN, instance.task()))
        .map_err(StartError::Engine)?;
    host.record(instance).map_err(StartError::Record)?;
    let network = NetworkSpec {
        name: instance.network.clone(),
        labels,
        internal: false,
    };
    engine
        .ensure_network(&network)
        .await
        .map_err(StartError::Engine)?;

    let variables = instance.variables(plan.environment(), plan.limits);
    let up = host.run(plan.up, &variables).await;
    // Even when the command failed: what it started before failing is still running.
    let report = workspace::audit(engine, &scope, plan.limits, stop_grace, mounts)
        .await
        .map_err(StartError::Engine)?;
    if report.violated() {
        return Err(StartError::Posture(Box::new(report)));
    }
    up.map_err(StartError::Up)?;
    if !served(engine, instance, &scope)
        .await
        .map_err(StartError::Engine)?
    {
        return Err(StartError::NotServed);
    }
    Ok(report)
}

async fn served(
    engine: &dyn ContainerEngine,
    instance: &Instance,
    scope: &Scope,
) -> Result<bool, EngineError> {
    let alias = instance.names.web_alias();
    for container in workspace::containers(engine, scope).await? {
        let on_network = container
            .networks
            .iter()
            .any(|n| n == instance.network.as_str());
        if container.state != ContainerState::Running || !on_network {
            continue;
        }
        if container.name.as_str() == alias.as_str() {
            return Ok(true);
        }
        match engine.inspect(&container.id).await {
            Ok(found) if found.network_names.iter().any(|n| n == alias.as_str()) => {
                return Ok(true)
            }
            Ok(_) | Err(EngineError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

/// Result of [`remove`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Removal {
    /// `workspace.down` failed or is not approved. It does not stop the removal.
    pub down_failure: Option<String>,
    pub cleanup: CleanupReport,
    /// Containers that bear the instance's name but that its labels do not give to it: stopped,
    /// never removed. A person removes them.
    pub kept: Vec<ContainerName>,
    /// Everything else that is left, one line each.
    pub failures: Vec<String>,
}

impl Removal {
    /// Nothing is left and the record is forgotten. Otherwise, [`remove`] again.
    pub fn is_complete(&self) -> bool {
        self.cleanup.is_complete() && self.kept.is_empty() && self.failures.is_empty()
    }
}

/// Remove the instance, whatever state it is in: `workspace.down`, then what is left (containers,
/// volumes, networks), then its network, and only then its record. It can be repeated.
pub async fn remove(
    engine: &dyn ContainerEngine,
    host: &dyn Host,
    instance: &Instance,
    plan: Plan<'_>,
    others: &[WorkspaceNames],
    stop_grace: Duration,
) -> Result<Removal, EngineError> {
    let scope = instance.scope(others)?;
    let mut removal = Removal::default();
    if let Some(down) = plan.down {
        let done = match host.approved(Command::Down, down) {
            Ok(()) => {
                let variables = instance.variables(plan.environment(), plan.limits);
                host.run(down, &variables).await
            }
            Err(why) => Err(why),
        };
        removal.down_failure = done.err();
    }
    removal.cleanup = workspace::cleanup(engine, &scope).await?;

    match workspace::kept(engine, &scope).await {
        Ok(kept) => removal.kept = kept.into_iter().map(|(name, _)| name).collect(),
        Err(error) => removal.failures.push(format!("containers: {error}")),
    }
    if !removal.kept.is_empty() {
        for container in engine.list_containers(&Selector::all()).await? {
            if !removal.kept.contains(&container.name) {
                continue;
            }
            if let Err(error) = engine.stop(&container.id, stop_grace).await {
                removal
                    .failures
                    .push(format!("{}: {error}", container.name));
            }
        }
    }
    if let Err(error) = engine.remove_network(&instance.network).await {
        removal
            .failures
            .push(format!("network {}: {error}", instance.network.as_str()));
    }
    if removal.is_complete() {
        if let Err(why) = host.forget(instance) {
            removal.failures.push(why);
        }
    }
    Ok(removal)
}
