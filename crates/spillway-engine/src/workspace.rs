//! What `spillway-env` does with the engine for one workspace: find its objects, audit its
//! containers after `workspace.up`, clean up after `workspace.down`, read stats and logs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::posture::{self, Advisory, Excess, MountRules, SharedMount, Violation};
use crate::{
    clean_text, ContainerEngine, ContainerId, ContainerInfo, ContainerName, ContainerPosture,
    ContainerState, ContainerStats, EngineError, LogLine, LogQuery, NameRule, NetworkName,
    ObjectKind, ObservedMount, RemoveOpts, Removed, ResourceLimits, Selector, Timestamp,
    WorkspaceNames, LABEL_KIND, LABEL_WORKSPACE,
};

/// `-` is Spillway's separator after the prefix, `_` the one Compose uses.
const SEPARATORS: [char; 2] = ['-', '_'];

/// Decides which objects belong to one workspace.
///
/// An object belongs to it when it carries the workspace's label, or when its name is
/// `ws-<slug>` or starts with `ws-<slug>-` or `ws-<slug>_`. The name alone is ambiguous when one
/// slug extends another (`ws-demo-2-web` starts with `ws-demo-`), hence `others`: a name that
/// matches a longer known slug, or a label naming another workspace, belongs to that one.
///
/// That is the scope of cleanup, stats and logs ([`Scope::owns`]). The posture audit has a wider
/// one ([`Scope::audits`]): a project sets the labels, so none of them exempts a container that
/// bears the workspace's name.
#[derive(Debug, Clone)]
pub struct Scope {
    names: WorkspaceNames,
    /// Every other workspace: its slug and what its names start with.
    others: Vec<(String, NameRule)>,
    edge: NetworkName,
}

impl Scope {
    /// `others`: every other workspace known on the environment. `edge`: the shared network,
    /// never part of a workspace.
    pub fn new(
        names: WorkspaceNames,
        others: &[WorkspaceNames],
        edge: NetworkName,
    ) -> Result<Self, EngineError> {
        let others = others
            .iter()
            .filter(|o| o.slug() != names.slug())
            .map(|o| {
                Ok((
                    o.slug().to_string(),
                    NameRule::new(o.prefix(), &SEPARATORS)?,
                ))
            })
            .collect::<Result<_, EngineError>>()?;
        Ok(Self {
            names,
            others,
            edge,
        })
    }

    pub fn names(&self) -> &WorkspaceNames {
        &self.names
    }

    fn rule(&self) -> Result<NameRule, EngineError> {
        NameRule::new(self.names.prefix(), &SEPARATORS)
    }

    /// The two queries whose union covers the workspace.
    fn selectors(&self) -> Result<[Selector; 2], EngineError> {
        Ok([
            Selector::label(LABEL_WORKSPACE, self.names.slug())?,
            Selector::name(self.rule()?),
        ])
    }

    pub fn owns(&self, name: &str, labels: &BTreeMap<String, String>) -> bool {
        if labels.get(LABEL_KIND).map(String::as_str) == Some(ObjectKind::Infra.as_str()) {
            return false;
        }
        match labels.get(LABEL_WORKSPACE) {
            Some(slug) => slug == self.names.slug(),
            None => self.bears_name(name),
        }
    }

    /// Whether the posture audit covers this container: it bears the workspace's name, whatever
    /// its labels, or it is labelled for this workspace. It may then be stopped, never removed:
    /// removal is decided by [`Scope::owns`].
    ///
    /// Spillway's proxy needs no exemption: its fixed name, `traefik`, is not a workspace name
    /// and it carries no workspace label.
    pub fn audits(&self, name: &str, labels: &BTreeMap<String, String>) -> bool {
        labels.get(LABEL_WORKSPACE).map(String::as_str) == Some(self.names.slug())
            || self.bears_name(name)
    }

    /// The longer workspace whose name this container bears, though it begins with this one's:
    /// [`audit`] looks at it too.
    fn longer_named(&self, name: &str, labels: &BTreeMap<String, String>) -> Option<&str> {
        let own = self.rule().is_ok_and(|rule| rule.matches(name));
        (own && !self.audits(name, labels))
            .then(|| self.named_after(name))
            .flatten()
    }

    /// The volumes of `posture` that this workspace's label or name claims, as violations.
    fn own_volumes(&self, posture: &ContainerPosture) -> Vec<Violation> {
        posture
            .mounts
            .iter()
            .filter_map(|mount| match mount {
                ObservedMount::Volume { name, labels, .. } => {
                    let labelled = labels.get(LABEL_WORKSPACE).map(String::as_str);
                    let ours = match labelled {
                        Some(slug) => slug == self.names.slug(),
                        None => self.bears_name(name),
                    };
                    ours.then(|| Violation::ForeignVolume {
                        volume: clean_text(name, 100),
                        workspace: self.names.slug().to_string(),
                        holder: None,
                    })
                }
                ObservedMount::Path { .. } => None,
            })
            .collect()
    }

    fn bears_name(&self, name: &str) -> bool {
        self.rule().is_ok_and(|rule| rule.matches(name)) && self.named_after(name).is_none()
    }

    /// The other workspace that `name` is of: the longest matching slug wins, this workspace's
    /// included.
    fn named_after(&self, name: &str) -> Option<&str> {
        let own = self.rule().is_ok_and(|rule| rule.matches(name));
        self.others
            .iter()
            .filter(|(slug, rule)| {
                rule.matches(name) && (!own || slug.len() > self.names.slug().len())
            })
            .max_by_key(|(slug, _)| slug.len())
            .map(|(slug, _)| slug.as_str())
    }

    /// The other workspace an object belongs to, by its label or its name.
    fn other_owner(&self, name: &str, labels: &BTreeMap<String, String>) -> Option<String> {
        match labels.get(LABEL_WORKSPACE) {
            Some(slug) if slug != self.names.slug() => Some(clean_text(slug, 80)),
            _ => self.named_after(name).map(str::to_string),
        }
    }

    /// The names a container answers to, in the form name resolution compares them.
    fn network_names(name: &str, posture: &ContainerPosture) -> BTreeSet<String> {
        std::iter::once(name)
            .chain(posture.network_names.iter().map(String::as_str))
            .map(|n| n.trim_end_matches('.').to_ascii_lowercase())
            .collect()
    }
}

/// The workspace's containers, in any state, sorted by name.
pub async fn containers(
    engine: &dyn ContainerEngine,
    scope: &Scope,
) -> Result<Vec<ContainerInfo>, EngineError> {
    select(engine, scope, Scope::owns).await
}

/// The containers of the two queries of the scope that `covers` keeps.
async fn select(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    covers: fn(&Scope, &str, &BTreeMap<String, String>) -> bool,
) -> Result<Vec<ContainerInfo>, EngineError> {
    let mut found = BTreeMap::new();
    for selector in scope.selectors()? {
        for info in engine.list_containers(&selector).await? {
            if covers(scope, info.name.as_str(), &info.labels) {
                found.insert(info.name.clone(), info);
            }
        }
    }
    Ok(found.into_values().collect())
}

/// The containers that bear the workspace's name and that [`cleanup`] never removes, with why:
/// their labels say they are not this workspace's. One of them can make a later `workspace.up`
/// fail, so the caller names them for a person to remove.
pub async fn kept(
    engine: &dyn ContainerEngine,
    scope: &Scope,
) -> Result<Vec<(ContainerName, String)>, EngineError> {
    Ok(select(engine, scope, Scope::audits)
        .await?
        .into_iter()
        .filter(|c| !scope.owns(c.name.as_str(), &c.labels))
        .map(|c| {
            let why = match c.labels.get(LABEL_WORKSPACE) {
                _ if c.labels.get(LABEL_KIND).map(String::as_str)
                    == Some(ObjectKind::Infra.as_str()) =>
                {
                    "labelled as shared infrastructure".to_string()
                }
                Some(other) => format!("labelled for workspace {}", clean_text(other, 80)),
                None => "not this workspace's".to_string(),
            };
            (c.name, why)
        })
        .collect())
}

/// Stats of the running containers of the workspace.
pub async fn stats(
    engine: &dyn ContainerEngine,
    scope: &Scope,
) -> Result<Vec<ContainerStats>, EngineError> {
    let ids: Vec<_> = containers(engine, scope)
        .await?
        .into_iter()
        .filter(|c| c.state == ContainerState::Running)
        .map(|c| c.id)
        .collect();
    engine.stats(&ids).await
}

/// The last lines of every container of the workspace, merged by time.
pub async fn logs(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    query: &LogQuery,
) -> Result<Vec<LogLine>, EngineError> {
    let mut lines = Vec::new();
    for container in containers(engine, scope).await? {
        match engine.logs(&container.id, query).await {
            Ok(more) => lines.extend(more),
            // Removed since it was listed.
            Err(EngineError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    lines.sort_by_key(|line| line.time);
    let excess = lines.len().saturating_sub(query.lines());
    lines.drain(..excess);
    Ok(lines)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContainerAudit {
    pub container: ContainerName,
    pub violations: Vec<Violation>,
    /// Limits above the applicable ones: to show as warnings, the workspace does not fail.
    pub excesses: Vec<Excess>,
    pub advisories: Vec<Advisory>,
    /// Mounts that are allowed but reach beyond the workspace: warnings too.
    pub shared: Vec<SharedMount>,
}

/// Result of [`audit`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuditReport {
    /// Containers with at least one violation, excess or advisory.
    pub findings: Vec<ContainerAudit>,
    /// Containers stopped because of a violation.
    pub stopped: Vec<ContainerName>,
    /// Containers that could not be stopped: they may still run.
    pub stop_failures: Vec<(ContainerName, EngineError)>,
    /// Containers whose restart policy could not be taken away: the engine may start them again.
    pub restart_failures: Vec<(ContainerName, EngineError)>,
}

impl AuditReport {
    /// `true`: the workspace fails with [`posture::POSTURE_VIOLATION`].
    pub fn violated(&self) -> bool {
        self.findings.iter().any(|f| !f.violations.is_empty())
    }

    /// One line per [`SharedMount`], for the caller to print as warnings.
    pub fn shared_warnings(&self) -> Vec<String> {
        self.findings
            .iter()
            .flat_map(|f| f.shared.iter().map(move |s| (&f.container, s)))
            .map(|(name, s)| format!("{}: {}: {s}", posture::SHARED_MOUNT, name.as_str()))
            .collect()
    }

    /// One line per limit above the applicable one, for the caller to print as warnings.
    pub fn warnings(&self) -> Vec<String> {
        self.findings
            .iter()
            .flat_map(|f| f.excesses.iter().map(move |e| (&f.container, e)))
            .map(|(name, e)| {
                format!(
                    "{}: {}: {e} (criterion {})",
                    posture::LIMIT_EXCEEDED,
                    name.as_str(),
                    e.criterion()
                )
            })
            .collect()
    }

    /// The workspace's `error` in plain text: the code, then each container with the criteria it
    /// breaks. `None` without a violation.
    pub fn error_message(&self) -> Option<String> {
        let broken: Vec<String> = self
            .findings
            .iter()
            .flat_map(|f| f.violations.iter().map(move |v| (&f.container, v)))
            .map(|(name, v)| format!("{}: {v} (criterion {})", name.as_str(), v.criterion()))
            .collect();
        (!broken.is_empty())
            .then(|| format!("{}: {}", posture::POSTURE_VIOLATION, broken.join("; ")))
    }
}

/// Audit the containers of [`Scope::audits`] after `workspace.up`, and look at every running
/// container of the shared network for one that takes a name it has no right to. One violation
/// stops all the audited containers and the one at fault. A container that cannot be inspected
/// counts as a violation; one that vanished in the meantime does not. A container that is stopped
/// and has a restart policy, or cannot be inspected, loses that policy first. `applicable`: the limits a
/// container may not exceed without a warning, the environment's values or those the project
/// declares ([`ResourceLimits::with_declared`]).
pub async fn audit(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    applicable: &ResourceLimits,
    stop_grace: Duration,
    mounts: &MountRules,
) -> Result<AuditReport, EngineError> {
    let containers = select(engine, scope, |scope, name, labels| {
        scope.audits(name, labels) || scope.longer_named(name, labels).is_some()
    })
    .await?;
    let all: Vec<&str> = containers.iter().map(|c| c.id.as_str()).collect();
    let ours: Vec<&str> = containers
        .iter()
        .filter(|c| scope.audits(c.name.as_str(), &c.labels))
        .map(|c| c.id.as_str())
        .collect();
    let mut around = engine.list_containers(&Selector::all()).await?;
    around.retain(|c| !scope.audits(c.name.as_str(), &c.labels));
    around.sort_by(|a, b| a.name.cmp(&b.name));
    let mut report = AuditReport::default();
    let mut elsewhere = Elsewhere::new(engine, scope, &around);
    // Those that a stop may not be enough for.
    let mut may_restart = BTreeSet::new();
    for container in &containers {
        let longer = scope.longer_named(container.name.as_str(), &container.labels);
        let rules = longer.map_or(mounts, |slug| mounts.of(slug));
        let siblings = if longer.is_some() { &all } else { &ours };
        let mut shared = Vec::new();
        let (violations, excesses, advisories) = match engine.inspect(&container.id).await {
            Ok(posture) => {
                if posture.restarts {
                    may_restart.insert(container.id.clone());
                }
                let mut violations = posture::audit(&posture, siblings, mounts.ports_of(longer));
                violations.extend(posture::mount_violations(&posture, rules));
                for name in Scope::network_names(container.name.as_str(), &posture) {
                    match scope.named_after(&name) {
                        Some(other) if Some(other) != longer => {
                            violations.push(Violation::ForeignName {
                                workspace: other.to_string(),
                                name: clean_text(&name, 100),
                            });
                        }
                        None if longer.is_some() && scope.bears_name(&name) => {
                            violations.push(Violation::TakesName(clean_text(&name, 100)));
                        }
                        _ => {}
                    }
                }
                shared = posture::shared_paths(&posture, rules);
                let (mut refused, volumes) = elsewhere
                    .foreign_volumes(&posture, container.created_at)
                    .await;
                shared.extend(volumes);
                // Judged as of its own workspace: that one's volumes are its own, ours are not.
                if let Some(owner) = longer {
                    refused.retain(|v| {
                        !matches!(v, Violation::ForeignVolume { workspace, .. } if workspace == owner)
                    });
                    refused.extend(scope.own_volumes(&posture));
                }
                violations.extend(refused);
                let (excesses, advisories) = if longer.is_some() {
                    shared.clear();
                    (Vec::new(), Vec::new())
                } else {
                    (
                        posture::excesses(&posture, applicable),
                        posture::advisories(&posture),
                    )
                };
                (violations, excesses, advisories)
            }
            Err(EngineError::NotFound(_)) => continue,
            Err(error) => {
                may_restart.insert(container.id.clone());
                (
                    vec![Violation::NotInspectable(error.to_string())],
                    Vec::new(),
                    Vec::new(),
                )
            }
        };
        if !violations.is_empty()
            || !excesses.is_empty()
            || !advisories.is_empty()
            || !shared.is_empty()
        {
            report.findings.push(ContainerAudit {
                container: container.name.clone(),
                violations,
                excesses,
                advisories,
                shared,
            });
        }
    }
    let intruders = intruders(&mut elsewhere, &around, &mut report).await;
    if report.violated() {
        // A container of a longer workspace is stopped only for what it broke itself.
        let at_fault = |c: &ContainerInfo| {
            report
                .findings
                .iter()
                .any(|f| f.container == c.name && !f.violations.is_empty())
        };
        let stopping: Vec<_> = containers
            .iter()
            .filter(|c| scope.longer_named(c.name.as_str(), &c.labels).is_none() || at_fault(c))
            .cloned()
            .chain(intruders)
            .collect();
        for container in stopping {
            let intruder_restarts = matches!(
                elsewhere.seen.get(&container.id),
                Some(Ok(Some(posture))) if posture.restarts
            );
            // Before the stop: the engine must not start it again in between.
            if intruder_restarts || may_restart.contains(&container.id) {
                match engine.disable_restart(&container.id).await {
                    Ok(()) | Err(EngineError::NotFound(_)) => {}
                    Err(error) => report
                        .restart_failures
                        .push((container.name.clone(), error)),
                }
            }
            match engine.stop(&container.id, stop_grace).await {
                Ok(()) => report.stopped.push(container.name),
                Err(EngineError::NotFound(_)) => {}
                Err(error) => report.stop_failures.push((container.name, error)),
            }
        }
    }
    Ok(report)
}

/// The running containers of the shared network, outside this workspace, that answer to a name of
/// this workspace, or, belonging to no workspace, to a name of another one: they are reported, and
/// returned to be stopped.
async fn intruders(
    elsewhere: &mut Elsewhere<'_>,
    around: &[ContainerInfo],
    report: &mut AuditReport,
) -> Vec<ContainerInfo> {
    let scope = elsewhere.scope;
    let mut found = Vec::new();
    for container in around {
        let shared = container.networks.iter().any(|n| n == scope.edge.as_str());
        let answers = matches!(
            container.state,
            ContainerState::Running | ContainerState::Unknown
        );
        let reported = report
            .findings
            .iter()
            .any(|f| f.container == container.name);
        if !shared || !answers || reported {
            continue;
        }
        let violations: Vec<_> = match elsewhere.inspect(container).await {
            Ok(None) => continue,
            Ok(Some(posture)) => {
                let nobody = scope
                    .other_owner(container.name.as_str(), &container.labels)
                    .is_none();
                Scope::network_names(container.name.as_str(), &posture)
                    .into_iter()
                    .filter_map(|name| {
                        if scope.bears_name(&name) {
                            return Some(Violation::TakesName(clean_text(&name, 100)));
                        }
                        let other = scope.named_after(&name).filter(|_| nobody)?;
                        Some(Violation::ForeignName {
                            workspace: other.to_string(),
                            name: clean_text(&name, 100),
                        })
                    })
                    .collect()
            }
            // Nothing shows it is at fault: refuse, and leave it alone.
            Err(error) => {
                report.findings.push(ContainerAudit {
                    container: container.name.clone(),
                    violations: vec![Violation::NotInspectable(error.to_string())],
                    excesses: Vec::new(),
                    advisories: Vec::new(),
                    shared: Vec::new(),
                });
                continue;
            }
        };
        if !violations.is_empty() {
            report.findings.push(ContainerAudit {
                container: container.name.clone(),
                violations,
                excesses: Vec::new(),
                advisories: Vec::new(),
                shared: Vec::new(),
            });
            found.push(container.clone());
        }
    }
    found
}

/// What the containers outside the workspace hold, each inspected once at most.
struct Elsewhere<'a> {
    engine: &'a dyn ContainerEngine,
    scope: &'a Scope,
    around: &'a [ContainerInfo],
    seen: BTreeMap<ContainerId, Result<Option<ContainerPosture>, EngineError>>,
}

impl<'a> Elsewhere<'a> {
    fn new(engine: &'a dyn ContainerEngine, scope: &'a Scope, around: &'a [ContainerInfo]) -> Self {
        Self {
            engine,
            scope,
            around,
            seen: BTreeMap::new(),
        }
    }

    /// `None`: gone since it was listed.
    async fn inspect(
        &mut self,
        container: &ContainerInfo,
    ) -> Result<Option<ContainerPosture>, EngineError> {
        if let Some(found) = self.seen.get(&container.id) {
            return found.clone();
        }
        let found = match self.engine.inspect(&container.id).await {
            Ok(posture) => Ok(Some(posture)),
            Err(EngineError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        };
        self.seen.insert(container.id.clone(), found.clone());
        found
    }

    /// The volumes of `posture` that are of another workspace, to refuse: by their label or name,
    /// or, for an anonymous one, because a container of another workspace mounted it first: one
    /// created no later than this one, `created`. A later borrower is refused by its own audit
    /// and takes nothing from the owner. A volume with a name of nobody's outlives the workspace
    /// and is open to the others: refused when it is writable; read-only, it only warns when
    /// another workspace mounted it that way.
    async fn foreign_volumes(
        &mut self,
        posture: &ContainerPosture,
        created: Option<Timestamp>,
    ) -> (Vec<Violation>, Vec<SharedMount>) {
        let scope = self.scope;
        let mut found = Vec::new();
        let mut shared = Vec::new();
        for mount in &posture.mounts {
            let ObservedMount::Volume {
                name,
                labels,
                writable,
                ..
            } = mount
            else {
                continue;
            };
            let foreign = |workspace: String, holder: Option<String>| Violation::ForeignVolume {
                volume: clean_text(name, 100),
                workspace,
                holder,
            };
            if let Some(other) = scope.other_owner(name, labels) {
                found.push(foreign(other, None));
                continue;
            }
            if labels.contains_key(LABEL_WORKSPACE) || scope.bears_name(name) {
                continue;
            }
            let anonymous = is_anonymous(name);
            if *writable && !anonymous {
                found.push(Violation::WritableVolume(clean_text(name, 100)));
                continue;
            }
            let around = self.around;
            for container in around {
                let Some(other) = scope.other_owner(container.name.as_str(), &container.labels)
                else {
                    continue;
                };
                if matches!((container.created_at, created), (Some(theirs), Some(ours)) if theirs > ours)
                {
                    continue;
                }
                match self.inspect(container).await {
                    Ok(Some(theirs)) if mounts_volume(&theirs, name) => {
                        let holder = container.name.as_str().to_string();
                        if anonymous {
                            found.push(foreign(other, Some(holder)));
                        } else {
                            shared.push(SharedMount::Volume {
                                volume: clean_text(name, 100),
                                workspace: other,
                                holder,
                            });
                        }
                        break;
                    }
                    Ok(_) => {}
                    // A volume with a name is never refused for who else holds it.
                    Err(_) if !anonymous => {}
                    Err(error) => {
                        found.push(Violation::NotInspectable(format!(
                            "whether volume {} is of another workspace is unknown: {error}",
                            clean_text(name, 100)
                        )));
                        break;
                    }
                }
            }
        }
        (found, shared)
    }
}

/// The engine names a volume that was given no name with 64 hexadecimal digits: it is the own
/// volume of the workspace whose container made it.
fn is_anonymous(volume: &str) -> bool {
    volume.len() == 64
        && volume
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn mounts_volume(posture: &ContainerPosture, volume: &str) -> bool {
    posture
        .mounts
        .iter()
        .any(|m| matches!(m, ObservedMount::Volume { name, .. } if name == volume))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectType {
    Container,
    Volume,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedObject {
    pub object: ObjectType,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupFailure {
    pub object: ObjectType,
    /// `None`: the objects of this type could not even be listed.
    pub name: Option<String>,
    pub error: EngineError,
}

/// Result of [`cleanup`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupReport {
    pub removed: Vec<RemovedObject>,
    pub failures: Vec<CleanupFailure>,
}

impl CleanupReport {
    /// Nothing is left. Otherwise, run the cleanup again.
    pub fn is_complete(&self) -> bool {
        self.failures.is_empty()
    }

    fn removed(&mut self, object: ObjectType, name: &str) {
        self.removed.push(RemovedObject {
            object,
            name: name.to_string(),
        });
    }

    fn failed(&mut self, object: ObjectType, name: Option<&str>, error: EngineError) {
        self.failures.push(CleanupFailure {
            object,
            name: name.map(str::to_string),
            error,
        });
    }
}

/// Remove what is left of a workspace after its `workspace.down` command: containers, then
/// volumes, then networks. A failure is reported and does not stop the others; running it again
/// finishes the job. The edge network and `infra` objects are never touched.
pub async fn cleanup(
    engine: &dyn ContainerEngine,
    scope: &Scope,
) -> Result<CleanupReport, EngineError> {
    let mut report = CleanupReport::default();
    let selectors = scope.selectors()?;

    match containers(engine, scope).await {
        Ok(list) => remove_containers(engine, list, &mut report).await,
        Err(error) => report.failed(ObjectType::Container, None, error),
    }

    let mut volumes = BTreeMap::new();
    for selector in &selectors {
        match engine.list_volumes(selector).await {
            Ok(list) => volumes.extend(list.into_iter().map(|v| (v.name, v.labels))),
            Err(error) => report.failed(ObjectType::Volume, None, error),
        }
    }
    for (name, labels) in volumes {
        if scope.owns(name.as_str(), &labels) {
            match engine.remove_volume(&name).await {
                Ok(Removed::Removed) => report.removed(ObjectType::Volume, name.as_str()),
                Ok(Removed::NotFound) => {}
                Err(error) => report.failed(ObjectType::Volume, Some(name.as_str()), error),
            }
        }
    }

    let mut networks = BTreeMap::new();
    for selector in &selectors {
        match engine.list_networks(selector).await {
            Ok(list) => networks.extend(list.into_iter().map(|n| (n.name, n.labels))),
            Err(error) => report.failed(ObjectType::Network, None, error),
        }
    }
    for (name, labels) in networks {
        if name != scope.edge && scope.owns(name.as_str(), &labels) {
            match engine.remove_network(&name).await {
                Ok(Removed::Removed) => report.removed(ObjectType::Network, name.as_str()),
                Ok(Removed::NotFound) => {}
                Err(error) => report.failed(ObjectType::Network, Some(name.as_str()), error),
            }
        }
    }
    Ok(report)
}

/// A container that others depend on is refused until they are gone, so go round again as long
/// as a round removes something.
async fn remove_containers(
    engine: &dyn ContainerEngine,
    list: Vec<ContainerInfo>,
    report: &mut CleanupReport,
) {
    let opts = RemoveOpts {
        force: true,
        anonymous_volumes: true,
    };
    let mut left: Vec<(ContainerId, ContainerName)> =
        list.into_iter().map(|c| (c.id, c.name)).collect();
    loop {
        let before = left.len();
        let mut failed = Vec::new();
        for (id, name) in left {
            match engine.remove(&id, opts).await {
                Ok(Removed::Removed) => report.removed(ObjectType::Container, name.as_str()),
                Ok(Removed::NotFound) => {}
                Err(error) => failed.push((id, name, error)),
            }
        }
        let retry = failed.len() < before
            && failed
                .iter()
                .any(|(_, _, e)| matches!(e, EngineError::Conflict(_)));
        if !retry {
            for (_, name, error) in failed {
                report.failed(ObjectType::Container, Some(name.as_str()), error);
            }
            return;
        }
        left = failed.into_iter().map(|(id, name, _)| (id, name)).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(slug: &str, others: &[&str]) -> Scope {
        let others: Vec<_> = others
            .iter()
            .map(|s| WorkspaceNames::new(*s).unwrap())
            .collect();
        Scope::new(
            WorkspaceNames::new(slug).unwrap(),
            &others,
            NetworkName::new("edge").unwrap(),
        )
        .unwrap()
    }

    fn labels(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn names_need_a_separator_and_respect_longer_slugs() {
        let none = labels(&[]);
        let demo = scope("demo", &["demo-2", "other"]);
        for yes in ["ws-demo", "ws-demo-web", "ws-demo_data", "ws-demo-22"] {
            assert!(demo.owns(yes, &none), "{yes}");
        }
        for no in [
            "ws-demo2",
            "ws-demo-2",
            "ws-demo-2-web",
            "ws-demo-2_data",
            "edge",
        ] {
            assert!(!demo.owns(no, &none), "{no}");
        }
        // A shorter slug does not take anything away from a longer one.
        assert!(scope("demo-2", &["demo"]).owns("ws-demo-2-web", &none));
    }

    #[test]
    fn no_label_takes_a_container_out_of_the_audit() {
        let demo = scope("demo", &["demo-2"]);
        let infra = labels(&[(LABEL_KIND, "infra")]);
        let foreign = labels(&[(LABEL_WORKSPACE, "demo-2")]);
        for found in [&infra, &foreign] {
            assert!(demo.audits("ws-demo-web", found));
            assert!(!demo.owns("ws-demo-web", found));
        }
        // Labelled for this workspace: audited whatever its name and kind.
        assert!(demo.audits("custom", &labels(&[(LABEL_WORKSPACE, "demo")])));
        assert!(demo.audits(
            "custom",
            &labels(&[(LABEL_WORKSPACE, "demo"), (LABEL_KIND, "infra")])
        ));
        // Not ours: the proxy, and the names of a longer slug.
        assert!(!demo.audits("traefik", &labels(&[])));
        assert!(!demo.audits("ws-demo-2-web", &foreign));
        assert!(!demo.audits("ws-demo-2-web", &infra));
    }

    #[test]
    fn labels_win_over_names() {
        let demo = scope("demo", &[]);
        assert!(demo.owns("anything", &labels(&[(LABEL_WORKSPACE, "demo")])));
        assert!(!demo.owns("ws-demo-web", &labels(&[(LABEL_WORKSPACE, "demo-web")])));
        assert!(!demo.owns(
            "ws-demo-web",
            &labels(&[(LABEL_WORKSPACE, "demo"), (LABEL_KIND, "infra")])
        ));
    }
}
