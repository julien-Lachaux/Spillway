//! What `spillway-env` does with the engine for one workspace: find its objects, audit its
//! containers after `workspace.up`, clean up after `workspace.down`, read stats and logs.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::posture::{self, Advisory, Excess, Violation};
use crate::{
    clean_text, ContainerEngine, ContainerId, ContainerInfo, ContainerName, ContainerState,
    ContainerStats, EngineError, LogLine, LogQuery, NameRule, NetworkName, ObjectKind, RemoveOpts,
    Removed, ResourceLimits, Selector, WorkspaceNames, LABEL_KIND, LABEL_WORKSPACE,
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
    others: Vec<NameRule>,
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
            .filter(|o| o.prefix().len() > names.prefix().len())
            .map(|o| NameRule::new(o.prefix(), &SEPARATORS))
            .collect::<Result<_, _>>()?;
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

    fn bears_name(&self, name: &str) -> bool {
        self.rule().is_ok_and(|rule| rule.matches(name))
            && !self.others.iter().any(|other| other.matches(name))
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
}

impl AuditReport {
    /// `true`: the workspace fails with [`posture::POSTURE_VIOLATION`].
    pub fn violated(&self) -> bool {
        self.findings.iter().any(|f| !f.violations.is_empty())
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

/// Audit the containers of [`Scope::audits`] after `workspace.up`. One violation in any of them stops
/// them all. A container that cannot be inspected counts as a violation; one that vanished in
/// the meantime does not. `applicable`: the limits a container may not exceed without a warning,
/// the environment's values or those the project declares ([`ResourceLimits::with_declared`]).
pub async fn audit(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    applicable: &ResourceLimits,
    stop_grace: Duration,
) -> Result<AuditReport, EngineError> {
    let containers = select(engine, scope, Scope::audits).await?;
    let siblings: Vec<&str> = containers.iter().map(|c| c.id.as_str()).collect();
    let mut report = AuditReport::default();
    for container in &containers {
        let (violations, excesses, advisories) = match engine.inspect(&container.id).await {
            Ok(posture) => (
                posture::audit(&posture, &siblings),
                posture::excesses(&posture, applicable),
                posture::advisories(&posture),
            ),
            Err(EngineError::NotFound(_)) => continue,
            Err(error) => (
                vec![Violation::NotInspectable(error.to_string())],
                Vec::new(),
                Vec::new(),
            ),
        };
        if !violations.is_empty() || !excesses.is_empty() || !advisories.is_empty() {
            report.findings.push(ContainerAudit {
                container: container.name.clone(),
                violations,
                excesses,
                advisories,
            });
        }
    }
    if report.violated() {
        for container in containers {
            match engine.stop(&container.id, stop_grace).await {
                Ok(()) => report.stopped.push(container.name),
                Err(EngineError::NotFound(_)) => {}
                Err(error) => report.stop_failures.push((container.name, error)),
            }
        }
    }
    Ok(report)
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
