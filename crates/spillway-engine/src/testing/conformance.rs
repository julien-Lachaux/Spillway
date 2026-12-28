//! The conformance suite: written once against the trait, run on every engine.
//!
//! An engine provides a [`Subject`]; a test runs [`run`], which plays every [`Case`] and always
//! removes what the cases created, even after a failure.

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;

use crate::posture::{self, Violation};
use crate::workspace::{self, ObjectType, Scope};
use crate::{
    satisfies, AddedCapability, CapabilityName, ContainerEngine, ContainerId, ContainerName,
    ContainerSpec, ContainerState, DnsLabel, EngineError, ExitOutcome, ImageRef, Labels, LogQuery,
    Mount, NameRule, NetworkAttachment, NetworkName, NetworkSpec, ObjectKind, PullPolicy,
    RemoveOpts, Removed, ResourceLimits, Selector, Timestamp, VolumeName, VolumeSpec,
    WorkspaceNames, LABEL_WORKSPACE,
};

/// Label of every object the suite creates; its value is [`Subject::run_id`].
pub const LABEL_TEST: &str = "io.spillway.test";

const MEMORY: u64 = 64 << 20;
const GRACE: Duration = Duration::from_secs(1);
const LONG: Duration = Duration::from_secs(60);

/// What a test container does. Each engine translates it to an `argv` for its test image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    RunForever,
    Exit(i32),
    /// Print the lines, then exit 0.
    Print(Vec<String>),
    /// Print the environment as `NAME=value` lines.
    PrintEnv,
    /// Print the kernel's values: `cpu <quota> <period>`, `memory <bytes>`, `swap <bytes>`,
    /// `pids <n>`.
    PrintLimits,
    /// Print the `CapEff:` and `NoNewPrivs:` lines of `/proc/self/status`.
    PrintPrivileges,
    /// Print `/proc/self/uid_map`.
    PrintUidMap,
    /// Allocate more than 64 MiB.
    Exhaust,
    /// Exit 0 if a file can be created at this path, another code otherwise.
    Write(String),
    /// Exit 0 if the name resolves, another code otherwise.
    Resolve(String),
}

/// An engine under test.
#[async_trait]
pub trait Subject: Send + Sync {
    fn engine(&self) -> &dyn ContainerEngine;
    /// An image already present, whose entry point runs `argv` as is.
    fn image(&self) -> ImageRef;
    fn argv(&self, program: &Program) -> Vec<String>;
    /// Short unique value (`a-z0-9`) that keeps this run's objects apart from any other.
    fn run_id(&self) -> &str;
    /// A directory of the environment that containers may read.
    fn shared_dir(&self) -> String;
    /// Start a container that runs forever as a project command would: outside the trait,
    /// without label, limit or hardening.
    async fn start_project_container(&self, name: &str) -> Result<(), EngineError>;
    /// Same as [`Subject::start_project_container`], with limits, hardening and a restart policy
    /// that restarts it always.
    async fn start_restarting_container(&self, name: &str) -> Result<(), EngineError>;
    /// Create an unlabelled volume and network, as a project command would.
    async fn create_project_storage(&self, volume: &str, network: &str) -> Result<(), EngineError>;
    /// Remove every object whose name contains [`Subject::run_id`], whatever its state.
    async fn sweep(&self) -> Result<(), EngineError>;
}

/// Why a case failed.
pub type Failure = String;
type Outcome = Result<(), Failure>;

macro_rules! ensure {
    ($cond:expr, $($why:tt)+) => {
        if !$cond {
            return Err(format!($($why)+));
        }
    };
}

/// Engine errors become failures that name the step.
trait Step<T> {
    fn step(self, what: &str) -> Result<T, Failure>;
}

impl<T> Step<T> for Result<T, EngineError> {
    fn step(self, what: &str) -> Result<T, Failure> {
        self.map_err(|e| format!("{what}: {e}"))
    }
}

fn expect_variant<T: std::fmt::Debug>(
    what: &str,
    result: Result<T, EngineError>,
    variant: &str,
) -> Outcome {
    match result {
        Err(e) if e.variant() == variant => Ok(()),
        other => Err(format!("{what}: expected {variant}, got {other:?}")),
    }
}

/// Helpers shared by the cases. Names contain the case and the run identifier.
struct Ctx<'a> {
    subject: &'a dyn Subject,
    case: &'static str,
}

impl<'a> Ctx<'a> {
    fn engine(&self) -> &'a dyn ContainerEngine {
        self.subject.engine()
    }

    /// Slug `t<run>-<case>`, so that `ws-<slug>-...` names are unique to this case.
    fn workspace(&self) -> Result<WorkspaceNames, Failure> {
        WorkspaceNames::new(format!("t{}-{}", self.subject.run_id(), self.case)).step("slug")
    }

    fn name(&self, suffix: &str) -> Result<String, Failure> {
        Ok(format!("{}-{suffix}", self.workspace()?.prefix()))
    }

    fn labels(&self) -> Result<Labels, Failure> {
        Labels::new(ObjectKind::Run, "conformance")
            .and_then(|l| l.with(LABEL_TEST, self.subject.run_id()))
            .step("labels")
    }

    fn spec(&self, suffix: &str, program: &Program) -> Result<ContainerSpec, Failure> {
        let mut spec = ContainerSpec::new(
            ContainerName::new(self.name(suffix)?).step("name")?,
            self.subject.image(),
            self.labels()?,
            ResourceLimits::new(0.5, MEMORY, 64).step("limits")?,
        );
        spec.argv = self.subject.argv(program);
        spec.stop_timeout = GRACE;
        Ok(spec)
    }

    async fn start(&self, spec: &ContainerSpec) -> Result<ContainerId, Failure> {
        let id = self.engine().create(spec).await.step("create")?;
        self.engine().start(&id).await.step("start")?;
        Ok(id)
    }

    /// Run a container to its end.
    async fn finish(
        &self,
        spec: &ContainerSpec,
    ) -> Result<(ContainerId, ExitOutcome, Vec<String>), Failure> {
        let id = self.start(spec).await?;
        let outcome = self.engine().wait(&id, Some(LONG)).await.step("wait")?;
        let lines = self
            .engine()
            .logs(&id, &LogQuery::tail(100))
            .await
            .step("logs")?;
        Ok((id, outcome, lines.into_iter().map(|l| l.text).collect()))
    }

    async fn network(&self, suffix: &str) -> Result<NetworkName, Failure> {
        let spec = NetworkSpec {
            name: NetworkName::new(self.name(suffix)?).step("name")?,
            labels: self.labels()?,
            internal: true,
        };
        self.engine().ensure_network(&spec).await.step("network")
    }

    async fn volume(&self, suffix: &str) -> Result<VolumeName, Failure> {
        let spec = VolumeSpec {
            name: VolumeName::new(self.name(suffix)?).step("name")?,
            labels: self.labels()?,
        };
        self.engine().ensure_volume(&spec).await.step("volume")
    }
}

macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case, by name.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[allow(non_camel_case_types)]
        pub enum Case { $($name),+ }

        impl Case {
            pub const ALL: &'static [Case] = &[$(Case::$name),+];

            pub fn name(self) -> &'static str {
                match self { $(Case::$name => stringify!($name)),+ }
            }
        }

        async fn play(case: Case, ctx: &Ctx<'_>) -> Outcome {
            match case { $(Case::$name => $name(ctx).await),+ }
        }
    };
}

cases![
    discovery,
    lifecycle,
    missing,
    conflict,
    refusals,
    rootless,
    hardening,
    limits,
    oom,
    timeout,
    environment,
    readonly,
    aliases,
    selection,
    storage,
    logs,
    stats,
    audit,
    cleanup,
];

/// Play every case, then sweep. Returns the failures as `case: reason`.
pub async fn run(subject: &dyn Subject) -> Vec<Failure> {
    let mut failures = Vec::new();
    for case in Case::ALL {
        if let Err(why) = run_case(subject, *case).await {
            failures.push(format!("{}: {why}", case.name()));
        }
    }
    if let Err(error) = subject.sweep().await {
        failures.push(format!("sweep: {error}"));
    }
    failures
}

/// Play one case, without sweeping.
pub async fn run_case(subject: &dyn Subject, case: Case) -> Result<(), Failure> {
    let ctx = Ctx {
        subject,
        case: case.name(),
    };
    play(case, &ctx).await
}

/// Section 5, and criterion 1: the engine says it is rootless and enforces limits.
async fn discovery(ctx: &Ctx<'_>) -> Outcome {
    let caps = ctx.engine().capabilities().await.step("capabilities")?;
    ensure!(
        caps.kind == ctx.engine().kind(),
        "kind differs from the engine's"
    );
    ensure!(!caps.version.is_empty(), "empty version");
    satisfies(&caps, &CapabilityName::ALL).map_err(|missing| format!("missing: {missing:?}"))?;
    let checks = ctx.engine().check().await.step("check")?;
    for id in [
        "engine-reachable",
        "engine-version",
        "engine-rootless",
        "engine-limits",
    ] {
        let check = checks.iter().find(|c| c.id == id);
        ensure!(
            check.is_some_and(|c| c.ok && !c.message.is_empty()),
            "check {id}: {check:?}"
        );
    }
    ensure!(
        checks.iter().any(|c| c.id == "edge-network"),
        "no edge-network check"
    );
    ctx.engine()
        .ensure_image(&ctx.subject.image(), PullPolicy::Never)
        .await
        .step("image")?;
    Ok(())
}

async fn lifecycle(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let spec = ctx.spec("a", &Program::RunForever)?;
    let sel = Selector::name(NameRule::new(spec.name.as_str(), &[]).step("rule")?);
    let state = |list: Vec<crate::ContainerInfo>| list.first().map(|c| c.state);

    let id = engine.create(&spec).await.step("create")?;
    let list = engine.list_containers(&sel).await.step("list")?;
    ensure!(list.len() == 1, "listed {} containers", list.len());
    ensure!(
        list[0].id == id && list[0].name == spec.name,
        "wrong container listed"
    );
    ensure!(list[0].created_at.is_some(), "no creation time");
    ensure!(
        state(list) == Some(ContainerState::Created),
        "not listed as created"
    );
    engine.start(&id).await.step("start")?;
    engine.start(&id).await.step("start again")?;
    let list = engine.list_containers(&sel).await.step("list")?;
    ensure!(
        state(list) == Some(ContainerState::Running),
        "not listed as running"
    );
    expect_variant(
        "remove while running",
        engine.remove(&id, RemoveOpts::default()).await,
        "conflict",
    )?;
    engine.stop(&id, GRACE).await.step("stop")?;
    engine.stop(&id, GRACE).await.step("stop again")?;
    let list = engine.list_containers(&sel).await.step("list")?;
    ensure!(
        state(list) == Some(ContainerState::Exited),
        "not listed as exited"
    );
    let opts = RemoveOpts::default();
    let first = engine.remove(&id, opts).await.step("remove")?;
    ensure!(first == Removed::Removed, "first removal: {first:?}");
    let again = engine.remove(&id, opts).await.step("remove again")?;
    ensure!(again == Removed::NotFound, "second removal: {again:?}");

    for code in [0, 3] {
        let spec = ctx.spec(&format!("exit{code}"), &Program::Exit(code))?;
        let (_, outcome, _) = ctx.finish(&spec).await?;
        ensure!(
            outcome == ExitOutcome::Exited(code),
            "exit {code}: {outcome:?}"
        );
    }
    Ok(())
}

async fn missing(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let id = ContainerId::new(ctx.name("ghost")?).step("id")?;
    let net = NetworkName::new(ctx.name("ghost")?).step("name")?;
    let vol = VolumeName::new(ctx.name("ghost")?).step("name")?;
    expect_variant("start", engine.start(&id).await, "not_found")?;
    expect_variant("stop", engine.stop(&id, GRACE).await, "not_found")?;
    expect_variant("wait", engine.wait(&id, Some(LONG)).await, "not_found")?;
    expect_variant("inspect", engine.inspect(&id).await, "not_found")?;
    expect_variant(
        "logs",
        engine.logs(&id, &LogQuery::tail(1)).await,
        "not_found",
    )?;
    expect_variant(
        "stats",
        engine.stats(std::slice::from_ref(&id)).await,
        "not_found",
    )?;
    for force in [true, false] {
        let opts = RemoveOpts {
            force,
            anonymous_volumes: true,
        };
        let removed = engine.remove(&id, opts).await.step("remove")?;
        ensure!(
            removed == Removed::NotFound,
            "remove (force {force}): {removed:?}"
        );
    }
    let removed = engine.remove_network(&net).await.step("remove network")?;
    ensure!(removed == Removed::NotFound, "remove network: {removed:?}");
    let removed = engine.remove_volume(&vol).await.step("remove volume")?;
    ensure!(removed == Removed::NotFound, "remove volume: {removed:?}");

    let ghost = ImageRef::new(format!("localhost/{}", ctx.name("ghost")?)).step("image")?;
    expect_variant(
        "image",
        engine.ensure_image(&ghost, PullPolicy::Never).await,
        "not_found",
    )?;
    let mut spec = ctx.spec("noimage", &Program::Exit(0))?;
    spec.image = ghost;
    expect_variant("create", engine.create(&spec).await, "not_found")
}

async fn conflict(ctx: &Ctx<'_>) -> Outcome {
    let spec = ctx.spec("a", &Program::Exit(0))?;
    ctx.engine().create(&spec).await.step("create")?;
    expect_variant("same name", ctx.engine().create(&spec).await, "conflict")
}

/// Criteria 2, 3 and 9: what a spec may not ask for is refused before anything exists.
async fn refusals(ctx: &Ctx<'_>) -> Outcome {
    let sources = [
        "/run",
        "/",
        "/proc",
        "/srv/engine.sock",
        "/srv/x,readonly=false",
    ];
    for source in sources {
        let mut spec = ctx.spec("a", &Program::Exit(0))?;
        spec.mounts.push(Mount::Bind {
            source: source.to_string(),
            target: "/mnt".to_string(),
            read_only: true,
        });
        expect_variant(source, ctx.engine().create(&spec).await, "invalid_spec")?;
    }
    let mut spec = ctx.spec("a", &Program::Exit(0))?;
    spec.env.insert("HOME*".into(), String::new());
    expect_variant("env", ctx.engine().create(&spec).await, "invalid_spec")?;
    let sel = Selector::name(NameRule::new(spec.name.as_str(), &[]).step("rule")?);
    let left = ctx.engine().list_containers(&sel).await.step("list")?;
    ensure!(left.is_empty(), "a refused container exists");
    Ok(())
}

/// Criterion 1: root in the container is another user on the environment.
async fn rootless(ctx: &Ctx<'_>) -> Outcome {
    let mut spec = ctx.spec("a", &Program::PrintUidMap)?;
    spec.security.user = Some("0".into());
    let (_, outcome, lines) = ctx.finish(&spec).await?;
    ensure!(outcome == ExitOutcome::Exited(0), "{outcome:?}");
    let root = lines
        .iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|f| f.first() == Some(&"0"))
        .ok_or("no mapping for root")?;
    ensure!(
        root.get(1).is_some_and(|outside| *outside != "0"),
        "root is mapped to root: {root:?}"
    );
    Ok(())
}

/// Criteria 2, 3, 5 and 6: the posture of a default container, as the engine reports it and as
/// the kernel applies it.
async fn hardening(ctx: &Ctx<'_>) -> Outcome {
    let (id, outcome, lines) = ctx
        .finish(&ctx.spec("a", &Program::PrintPrivileges)?)
        .await?;
    ensure!(outcome == ExitOutcome::Exited(0), "{outcome:?}");
    let value = |key: &str| {
        let line = lines.iter().find_map(|l| l.strip_prefix(key));
        line.map(str::trim).unwrap_or_default().to_string()
    };
    let caps = value("CapEff:");
    ensure!(
        !caps.is_empty() && caps.chars().all(|c| c == '0'),
        "capabilities: {lines:?}"
    );
    ensure!(value("NoNewPrivs:") == "1", "new privileges: {lines:?}");
    let posture = ctx.engine().inspect(&id).await.step("inspect")?;
    let violations = posture::audit(&posture, &[], &Default::default());
    ensure!(violations.is_empty(), "violations: {violations:?}");
    let advisories = posture::advisories(&posture);
    ensure!(advisories.is_empty(), "advisories: {advisories:?}");
    let limits = posture.limits;
    ensure!(
        limits.cpus.is_some_and(|c| (c - 0.5).abs() < 0.001)
            && limits.memory_bytes == Some(MEMORY)
            && limits.pids == Some(64),
        "reported limits: {limits:?}"
    );

    let mut spec = ctx.spec("cap", &Program::Exit(0))?;
    spec.security.cap_add = vec![AddedCapability::NetBindService];
    let id = ctx.engine().create(&spec).await.step("create")?;
    let posture = ctx.engine().inspect(&id).await.step("inspect")?;
    ensure!(
        posture.effective_capabilities == ["CAP_NET_BIND_SERVICE"],
        "effective capabilities: {:?}",
        posture.effective_capabilities
    );
    ensure!(
        posture::audit(&posture, &[], &Default::default()).is_empty(),
        "an allowed capability is reported"
    );
    Ok(())
}

/// Criterion 4: the kernel has the limits.
async fn limits(ctx: &Ctx<'_>) -> Outcome {
    let (_, outcome, lines) = ctx.finish(&ctx.spec("a", &Program::PrintLimits)?).await?;
    ensure!(outcome == ExitOutcome::Exited(0), "{outcome:?}: {lines:?}");
    let memory = format!("memory {MEMORY}");
    for expected in ["cpu 50000 100000", memory.as_str(), "swap 0", "pids 64"] {
        ensure!(
            lines.iter().any(|l| l == expected),
            "no {expected:?} in {lines:?}"
        );
    }
    Ok(())
}

/// Criterion 4: going over the memory limit kills the container.
async fn oom(ctx: &Ctx<'_>) -> Outcome {
    let (_, outcome, _) = ctx.finish(&ctx.spec("a", &Program::Exhaust)?).await?;
    ensure!(outcome == ExitOutcome::OomKilled, "{outcome:?}");
    Ok(())
}

async fn timeout(ctx: &Ctx<'_>) -> Outcome {
    let id = ctx.start(&ctx.spec("a", &Program::RunForever)?).await?;
    let wait = |limit| ctx.engine().wait(&id, Some(limit));
    let outcome = wait(Duration::from_millis(500)).await.step("wait")?;
    ensure!(outcome == ExitOutcome::TimedOut, "running: {outcome:?}");
    ctx.engine().stop(&id, GRACE).await.step("stop")?;
    let outcome = wait(LONG).await.step("wait")?;
    ensure!(outcome == ExitOutcome::Killed, "stopped: {outcome:?}");
    Ok(())
}

/// Criterion 9: only what the spec says, plus what the runtime itself defines.
async fn environment(ctx: &Ctx<'_>) -> Outcome {
    let mut spec = ctx.spec("a", &Program::PrintEnv)?;
    spec.env.insert("GREETING".into(), "a b=c".into());
    let (_, _, lines) = ctx.finish(&spec).await?;
    ensure!(
        lines.iter().any(|l| l == "GREETING=a b=c"),
        "variable not passed: {lines:?}"
    );
    let own = [
        "GREETING",
        "PATH",
        "HOME",
        "HOSTNAME",
        "container",
        "PWD",
        "SHLVL",
        "TERM",
    ];
    for line in &lines {
        let name = line.split('=').next().unwrap_or_default();
        ensure!(own.contains(&name), "unexpected variable {name}");
    }
    Ok(())
}

/// Criterion 6.
async fn readonly(ctx: &Ctx<'_>) -> Outcome {
    let volume = ctx.volume("data").await?;
    for (suffix, path, ok) in [
        ("root", "/new", false),
        ("bind", "/shared/new", false),
        ("rovol", "/kept/new", false),
        ("vol", "/data/new", true),
        ("tmpfs", "/scratch/new", true),
    ] {
        let mut spec = ctx.spec(suffix, &Program::Write(path.into()))?;
        spec.mounts = vec![
            Mount::Bind {
                source: ctx.subject.shared_dir(),
                target: "/shared".into(),
                read_only: true,
            },
            Mount::Volume {
                name: volume.clone(),
                target: "/kept".into(),
                read_only: true,
            },
            Mount::Volume {
                name: volume.clone(),
                target: "/data".into(),
                read_only: false,
            },
            Mount::Tmpfs {
                target: "/scratch".into(),
                size_bytes: 1 << 20,
            },
        ];
        let (_, outcome, _) = ctx.finish(&spec).await?;
        let wrote = outcome == ExitOutcome::Exited(0);
        ensure!(wrote == ok, "writing {path}: {outcome:?}");
    }
    Ok(())
}

async fn aliases(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let (front, back) = (ctx.network("front").await?, ctx.network("back").await?);
    let alias = ctx.workspace()?.web_alias();
    let extra = DnsLabel::new("late-alias").step("alias")?;
    let on = |network: &NetworkName, aliases: Vec<DnsLabel>| NetworkAttachment {
        network: network.clone(),
        aliases,
    };
    let mut server = ctx.spec("server", &Program::RunForever)?;
    server.networks = vec![on(&front, vec![alias.clone()])];
    let server = ctx.start(&server).await?;
    engine
        .connect(&server, &back, std::slice::from_ref(&extra))
        .await
        .step("connect")?;
    expect_variant(
        "connect twice",
        engine.connect(&server, &back, &[]).await,
        "conflict",
    )?;
    for (suffix, network, name, ok) in [
        ("c1", &front, &alias, true),
        ("c2", &back, &extra, true),
        ("c3", &back, &alias, false),
    ] {
        let mut client = ctx.spec(suffix, &Program::Resolve(name.to_string()))?;
        client.networks = vec![on(network, vec![])];
        let (_, outcome, _) = ctx.finish(&client).await?;
        let resolved = outcome == ExitOutcome::Exited(0);
        ensure!(resolved == ok, "{name} on {network}: {outcome:?}");
    }
    let ghost = NetworkName::new(ctx.name("ghost")?).step("name")?;
    expect_variant(
        "connect to nothing",
        engine.connect(&server, &ghost, &[]).await,
        "not_found",
    )
}

async fn selection(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let mut names = Vec::new();
    for (suffix, slug) in [("x", "one"), ("x-1", "two"), ("x_2", "one"), ("xy", "one")] {
        let mut spec = ctx.spec(suffix, &Program::Exit(0))?;
        spec.labels = ctx.labels()?.with(LABEL_WORKSPACE, slug).step("label")?;
        engine.create(&spec).await.step("create")?;
        names.push(spec.name.to_string());
    }
    let rule = NameRule::new(&ctx.name("x")?, &['-', '_']).step("rule")?;
    let one = Selector::label(LABEL_TEST, ctx.subject.run_id())
        .and_then(|s| s.and_label(LABEL_WORKSPACE, "one"))
        .step("selector")?;
    for (what, sel, expected) in [
        ("name", Selector::name(rule.clone()), vec![0, 1, 2]),
        ("label", one.clone(), vec![0, 2, 3]),
        ("both", one.and_name(rule), vec![0, 2]),
    ] {
        let found = engine.list_containers(&sel).await.step("list")?;
        let mut found: Vec<_> = found.iter().map(|c| c.name.to_string()).collect();
        found.sort_unstable();
        let mut expected: Vec<_> = expected
            .into_iter()
            .map(|i: usize| names[i].clone())
            .collect();
        expected.sort_unstable();
        ensure!(found == expected, "by {what}: {found:?}");
    }
    Ok(())
}

async fn storage(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let (volume, network) = (ctx.volume("data").await?, ctx.network("net").await?);
    ctx.volume("data").await?;
    ctx.network("net").await?;
    let sel = Selector::label(LABEL_TEST, ctx.subject.run_id())
        .step("selector")?
        .and_name(NameRule::new(ctx.workspace()?.prefix(), &['-']).step("rule")?);
    let volumes = engine.list_volumes(&sel).await.step("list volumes")?;
    ensure!(
        volumes.len() == 1 && volumes[0].name == volume,
        "volumes: {volumes:?}"
    );
    let networks = engine.list_networks(&sel).await.step("list networks")?;
    ensure!(
        networks.len() == 1 && networks[0].name == network,
        "networks: {networks:?}"
    );

    let mut spec = ctx.spec("user", &Program::Exit(0))?;
    spec.mounts.push(Mount::Volume {
        name: volume.clone(),
        target: "/data".into(),
        read_only: false,
    });
    spec.networks.push(NetworkAttachment {
        network: network.clone(),
        aliases: vec![],
    });
    let id = engine.create(&spec).await.step("create")?;
    expect_variant(
        "volume in use",
        engine.remove_volume(&volume).await,
        "conflict",
    )?;
    expect_variant(
        "network in use",
        engine.remove_network(&network).await,
        "conflict",
    )?;
    engine
        .remove(&id, RemoveOpts::default())
        .await
        .step("remove")?;
    for expected in [Removed::Removed, Removed::NotFound] {
        let v = engine.remove_volume(&volume).await.step("remove volume")?;
        let n = engine
            .remove_network(&network)
            .await
            .step("remove network")?;
        ensure!(v == expected && n == expected, "removals: {v:?}, {n:?}");
    }
    Ok(())
}

/// Criterion 8: log lines are cleaned, capped, timed and in order.
async fn logs(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let long = "x".repeat(6000);
    let lines = ["first", "\u{1b}[31mred\u{7}", long.as_str(), "last"];
    let program = Program::Print(lines.iter().map(ToString::to_string).collect());
    let spec = ctx.spec("a", &program)?;
    let (id, _, texts) = ctx.finish(&spec).await?;
    ensure!(texts.len() == 4, "{} lines", texts.len());
    ensure!(
        texts[0] == "first" && texts[1] == "[31mred" && texts[3] == "last",
        "texts: {:?}",
        [&texts[0], &texts[1], &texts[3]]
    );
    ensure!(
        texts[2].len() == crate::MAX_LOG_LINE_CHARS,
        "long line: {}",
        texts[2].len()
    );
    let tail = engine.logs(&id, &LogQuery::tail(2)).await.step("logs")?;
    ensure!(
        tail.len() == 2 && tail[1].text == "last" && tail[1].container == spec.name,
        "tail: {} lines",
        tail.len()
    );
    ensure!(tail[0].time <= tail[1].time, "lines out of order");
    let mut later = LogQuery::tail(10);
    later.since = Timestamp::from_unix(tail[1].time.unix_seconds() + 3600);
    let none = engine.logs(&id, &later).await.step("logs since")?;
    ensure!(none.is_empty(), "{} lines from the future", none.len());
    let none = engine
        .logs(&id, &LogQuery::tail(0))
        .await
        .step("logs, no line")?;
    ensure!(none.is_empty(), "{} lines for a tail of 0", none.len());
    Ok(())
}

async fn stats(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let spec = ctx.spec("a", &Program::RunForever)?;
    let id = ctx.start(&spec).await?;
    let all = engine
        .stats(std::slice::from_ref(&id))
        .await
        .step("stats")?;
    ensure!(all.len() == 1, "{} entries", all.len());
    let one = &all[0];
    ensure!(one.name == spec.name, "name {}", one.name);
    ensure!(
        one.pids >= 1 && one.mem_bytes > 0 && one.cpu_percent >= 0.0,
        "{one:?}"
    );
    // Engines may round the limit they print.
    ensure!(
        one.mem_limit_bytes.abs_diff(MEMORY) < MEMORY / 100,
        "{one:?}"
    );
    let none = engine.stats(&[]).await.step("stats of nothing")?;
    ensure!(none.is_empty(), "{} entries for no id", none.len());
    Ok(())
}

fn scope(ctx: &Ctx<'_>, others: &[WorkspaceNames]) -> Result<Scope, Failure> {
    let edge = NetworkName::new(ctx.name("edge")?).step("edge")?;
    Scope::new(ctx.workspace()?, others, edge).step("scope")
}

/// Section 9, criterion 7: a project container that breaks the baseline stops the workspace.
async fn audit(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let good = ctx.spec("good", &Program::RunForever)?;
    ctx.start(&good).await?;
    let scope = scope(ctx, &[])?;
    let report = workspace::audit(engine, &scope, &good.resources, GRACE, &Default::default())
        .await
        .step("audit")?;
    ensure!(
        !report.violated() && report.stopped.is_empty(),
        "compliant workspace: {report:?}"
    );
    ensure!(report.warnings().is_empty(), "within limits: {report:?}");
    let lower = ResourceLimits::new(0.01, ResourceLimits::MIN_MEMORY_BYTES, 1).step("limits")?;
    let report = workspace::audit(engine, &scope, &lower, GRACE, &Default::default())
        .await
        .step("audit")?;
    ensure!(
        !report.violated() && report.stopped.is_empty() && report.warnings().len() == 3,
        "above the applicable limits: {report:?}"
    );

    let restarting = ctx.name("again")?;
    ctx.subject
        .start_restarting_container(&restarting)
        .await
        .step("restarting container")?;
    let report = workspace::audit(engine, &scope, &good.resources, GRACE, &Default::default())
        .await
        .step("audit")?;
    let found = report
        .findings
        .iter()
        .find(|f| f.container.as_str() == restarting);
    ensure!(
        found.is_some_and(|f| f.violations == [Violation::RestartPolicy]),
        "restart policy: {report:?}"
    );
    ensure!(
        report.stopped.len() == 2
            && report.stop_failures.is_empty()
            && report.restart_failures.is_empty(),
        "stopped: {report:?}"
    );
    let listed = workspace::containers(engine, &scope).await.step("list")?;
    let id = listed
        .iter()
        .find(|c| c.name.as_str() == restarting)
        .map(|c| c.id.clone())
        .ok_or("the refused container is gone")?;
    let posture = engine.inspect(&id).await.step("inspect")?;
    ensure!(!posture.restarts, "it can still be restarted");
    engine
        .remove(&id, RemoveOpts::default())
        .await
        .step("remove")?;
    // The stop above took the compliant one with it.
    let listed = workspace::containers(engine, &scope).await.step("list")?;
    for container in listed {
        engine.start(&container.id).await.step("start")?;
    }

    let bad = ctx.name("bad")?;
    ctx.subject
        .start_project_container(&bad)
        .await
        .step("project container")?;
    let report = workspace::audit(engine, &scope, &good.resources, GRACE, &Default::default())
        .await
        .step("audit")?;
    ensure!(report.violated(), "not reported: {report:?}");
    let found = report.findings.iter().find(|f| f.container.as_str() == bad);
    let found = found.map(|f| f.violations.clone()).unwrap_or_default();
    for expected in [
        Violation::NoCpuLimit,
        Violation::NoMemoryLimit,
        Violation::NewPrivilegesAllowed,
    ] {
        ensure!(found.contains(&expected), "no {expected:?} in {found:?}");
    }
    ensure!(
        report.stopped.len() == 2 && report.stop_failures.is_empty(),
        "stopped: {report:?}"
    );
    let running = workspace::containers(engine, &scope)
        .await
        .step("list")?
        .iter()
        .any(|c| c.state == ContainerState::Running);
    ensure!(!running, "a container still runs");
    Ok(())
}

/// Section 7.1: labelled and unlabelled objects go; a sibling and the edge network stay.
async fn cleanup(ctx: &Ctx<'_>) -> Outcome {
    let engine = ctx.engine();
    let ws = ctx.workspace()?;
    let sibling = WorkspaceNames::new(format!("{}-2", ws.slug())).step("slug")?;
    let scope = scope(ctx, std::slice::from_ref(&sibling))?;

    ctx.subject
        .start_project_container(&format!("{}-web", ws.prefix()))
        .await
        .step("container")?;
    let (volume, network) = (
        format!("{}_data", ws.prefix()),
        format!("{}_app", ws.prefix()),
    );
    ctx.subject
        .create_project_storage(&volume, &network)
        .await
        .step("storage")?;
    ctx.subject
        .start_project_container(&format!("{}-web", sibling.prefix()))
        .await
        .step("sibling")?;
    ctx.subject
        .create_project_storage(
            &format!("{}_data", sibling.prefix()),
            &format!("{}_app", sibling.prefix()),
        )
        .await
        .step("sibling storage")?;
    ctx.network("edge").await?;
    // Found by its label only.
    let labelled = VolumeSpec {
        name: VolumeName::new(format!("t{}-labelled", ctx.subject.run_id())).step("name")?,
        labels: ctx
            .labels()?
            .with(LABEL_WORKSPACE, ws.slug())
            .step("label")?,
    };
    engine.ensure_volume(&labelled).await.step("volume")?;

    let report = workspace::cleanup(engine, &scope).await.step("cleanup")?;
    ensure!(report.is_complete(), "failures: {:?}", report.failures);
    let mut count = BTreeMap::new();
    for removed in &report.removed {
        *count.entry(format!("{:?}", removed.object)).or_insert(0) += 1;
    }
    let expected = BTreeMap::from([
        (format!("{:?}", ObjectType::Container), 1),
        (format!("{:?}", ObjectType::Network), 1),
        (format!("{:?}", ObjectType::Volume), 2),
    ]);
    ensure!(count == expected, "removed: {:?}", report.removed);

    let left = Selector::name(NameRule::new(sibling.prefix(), &['-', '_']).step("rule")?);
    let kept = (
        engine.list_containers(&left).await.step("list")?.len(),
        engine.list_volumes(&left).await.step("list")?.len(),
        engine.list_networks(&left).await.step("list")?.len(),
    );
    ensure!(kept == (1, 1, 1), "sibling objects left: {kept:?}");
    let edge = Selector::name(NameRule::new(&ctx.name("edge")?, &[]).step("rule")?);
    ensure!(
        engine.list_networks(&edge).await.step("list")?.len() == 1,
        "the edge network was removed"
    );
    let again = workspace::cleanup(engine, &scope).await.step("cleanup")?;
    ensure!(
        again == workspace::CleanupReport::default(),
        "second run: {again:?}"
    );
    Ok(())
}
