//! What happened to the environments, as the workstation observed it: the difference between two
//! readings of one environment (`specs/spec-ui-data.md`, "Who records what"). Only what no other
//! journal keeps is recorded here, with identifiers and stable words: never a message, an output
//! or what a model said.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use semver::Version;
use serde::{Deserialize, Serialize};
use spillway_common::workspace::{Workspace, WorkspaceState};

use crate::snapshot::{Snapshot, Status};

/// Longest text taken from what an environment says.
const MAX_TEXT_BYTES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Fact {
    EnvironmentAdded,
    EnvironmentRemoved,
    /// It stopped answering, answers again, or changed how it cannot be used.
    EnvironmentStatus {
        status: Status,
    },
    EnvironmentUpdated {
        from: String,
        to: String,
    },
    /// It runs an older version than this client.
    UpdateAvailable {
        version: String,
    },
    WorkspaceCreated {
        slug: String,
        project: String,
        branch: String,
        by: String,
    },
    WorkspaceState {
        slug: String,
        project: String,
        branch: String,
        state: WorkspaceState,
        /// The error code of the contract, for a failure.
        code: Option<String>,
    },
    WorkspaceRemoved {
        slug: String,
        project: String,
        branch: String,
    },
    ProjectAdded {
        project: String,
    },
    ProjectRemoved {
        project: String,
    },
    KeyRevoked {
        project: String,
    },
    /// The operator changed the trusted repositories from this workstation.
    RepositoryTrusted {
        repository: String,
    },
    RepositoryUntrusted {
        repository: String,
    },
    OrchestratorStarted,
    OrchestratorStopped,
    ProjectAssigned {
        project: String,
    },
    ProjectReleased {
        project: String,
    },
}

/// A fact and when it happened: as its source dates it, else when it was observed (UTC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub at: String,
    pub environment: String,
    #[serde(flatten)]
    pub fact: Fact,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SeenWorkspace {
    project: String,
    branch: String,
    state: WorkspaceState,
    created_at: String,
}

/// What the next reading of an environment is compared with. What it did not say keeps its last
/// value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The first reading: what ended before is not news.
    pub since: String,
    status: Status,
    version: Option<String>,
    /// The client version it was last said to be behind.
    behind: Option<String>,
    workspaces: Option<BTreeMap<String, SeenWorkspace>>,
    projects: Option<BTreeSet<String>>,
    revoked: BTreeSet<String>,
}

/// Same, for the orchestrator of an environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenOrchestrator {
    pub running: bool,
    pub since: Option<String>,
    pub projects: BTreeSet<String>,
}

/// One line of bounded text.
pub(crate) fn clean(text: &str) -> String {
    let mut kept = String::new();
    for c in text.chars().filter(|c| !unsafe_char(*c)) {
        if kept.len() + c.len_utf8() > MAX_TEXT_BYTES {
            break;
        }
        kept.push(c);
    }
    kept
}

/// Control characters, and those that reorder or hide the text around them.
fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// The time a source gives, never later than `now`; `now` when it is unreadable.
fn dated(at: &str, now: &str) -> String {
    match (at.parse::<Timestamp>(), now.parse::<Timestamp>()) {
        (Ok(at), Ok(now)) => at.min(now).to_string(),
        _ => now.into(),
    }
}

/// Whether `version` is older than `than`; `false` when they cannot be compared.
fn older(version: &str, than: &str) -> bool {
    matches!((Version::parse(version), Version::parse(than)), (Ok(a), Ok(b)) if a < b)
}

fn seen_workspaces(list: &[Workspace]) -> BTreeMap<String, SeenWorkspace> {
    list.iter()
        .map(|w| {
            let seen = SeenWorkspace {
                project: clean(&w.project),
                branch: clean(&w.branch),
                state: w.state,
                created_at: clean(&w.created_at),
            };
            (clean(&w.slug), seen)
        })
        .collect()
}

fn workspaces(
    before: &BTreeMap<String, SeenWorkspace>,
    after: &BTreeMap<String, SeenWorkspace>,
    list: &[Workspace],
    now: &str,
    mut say: impl FnMut(String, Fact),
) {
    for (slug, w) in before.iter().filter(|(slug, _)| !after.contains_key(*slug)) {
        let fact = Fact::WorkspaceRemoved {
            slug: slug.clone(),
            project: w.project.clone(),
            branch: w.branch.clone(),
        };
        say(now.into(), fact);
    }
    for (slug, w) in after {
        let told = list.iter().find(|one| clean(&one.slug) == *slug);
        // Removed and made again between two readings: another workspace.
        let old = before.get(slug).filter(|b| b.created_at == w.created_at);
        if old.is_none() {
            let fact = Fact::WorkspaceCreated {
                slug: slug.clone(),
                project: w.project.clone(),
                branch: w.branch.clone(),
                by: told.map(|t| clean(&t.created_by)).unwrap_or_default(),
            };
            say(dated(&w.created_at, now), fact);
        }
        // Its removal is said once it is gone.
        if old.map(|o| o.state) != Some(w.state) && w.state != WorkspaceState::Removing {
            let fact = Fact::WorkspaceState {
                slug: slug.clone(),
                project: w.project.clone(),
                branch: w.branch.clone(),
                state: w.state,
                code: told
                    .and_then(|t| t.error.as_ref())
                    .filter(|_| w.state == WorkspaceState::Failed)
                    .map(|e| clean(&e.code)),
            };
            say(now.into(), fact);
        }
    }
}

/// Compare a reading with the one before. `known`: the environment was already in the list when
/// nothing had been compared yet (a database of an earlier version). `client` is this client's
/// version. The first reading is the starting point: only the arrival of the environment, and an
/// update to make, are said of it.
pub fn observe(
    before: Option<&Seen>,
    known: bool,
    snapshot: &Snapshot,
    client: &str,
    now: &str,
) -> (Seen, Vec<Event>) {
    let environment = snapshot.label();
    let mut events = Vec::new();
    let mut say = |at: String, fact: Fact| {
        events.push(Event {
            at,
            environment: environment.into(),
            fact,
        });
    };
    let mut next = before.cloned().unwrap_or_else(|| Seen {
        since: now.into(),
        status: snapshot.status,
        version: None,
        behind: None,
        workspaces: None,
        projects: None,
        revoked: BTreeSet::new(),
    });
    if before.is_none() && !known {
        say(now.into(), Fact::EnvironmentAdded);
    }
    if next.status != snapshot.status {
        next.status = snapshot.status;
        let status = snapshot.status;
        say(now.into(), Fact::EnvironmentStatus { status });
    }
    // What a silent environment said last is not a new reading.
    if snapshot.status != Status::Ok {
        return (next, events);
    }
    if let Some(version) = snapshot.version.as_deref().map(clean) {
        if let Some(from) = next.version.replace(version.clone()) {
            if from != version {
                let to = version.clone();
                say(now.into(), Fact::EnvironmentUpdated { from, to });
            }
        }
        if older(&version, client) {
            if next.behind.as_deref() != Some(client) {
                next.behind = Some(client.into());
                let version = client.into();
                say(now.into(), Fact::UpdateAvailable { version });
            }
        } else {
            next.behind = None;
        }
    }
    if let Some(list) = &snapshot.repositories {
        let projects: BTreeSet<String> = list.iter().map(|r| clean(&r.project)).collect();
        if let Some(old) = next.projects.replace(projects.clone()) {
            for project in projects.difference(&old).cloned() {
                say(now.into(), Fact::ProjectAdded { project });
            }
            for project in old.difference(&projects).cloned() {
                say(now.into(), Fact::ProjectRemoved { project });
            }
        }
        // Judged from the clones: unknown without them.
        let revoked: BTreeSet<String> = snapshot.revoked_keys.iter().map(|p| clean(p)).collect();
        if before.is_some() {
            for project in revoked.difference(&next.revoked).cloned() {
                say(now.into(), Fact::KeyRevoked { project });
            }
        }
        next.revoked = revoked;
    }
    if let Some(list) = &snapshot.workspaces {
        let current = seen_workspaces(list);
        if let Some(old) = next.workspaces.replace(current.clone()) {
            workspaces(&old, &current, list, now, &mut say);
        }
    }
    (next, events)
}

/// Same, for the orchestrator of `environment`, which answered. The first reading says nothing.
pub fn observe_orchestrator(
    before: Option<&SeenOrchestrator>,
    after: &SeenOrchestrator,
    environment: &str,
    now: &str,
) -> Vec<Event> {
    let Some(before) = before else {
        return Vec::new();
    };
    let event = |at: String, fact: Fact| Event {
        at,
        environment: environment.into(),
        fact,
    };
    let mut events = Vec::new();
    if after.running && (!before.running || before.since != after.since) {
        let at = after
            .since
            .as_deref()
            .map_or(now.into(), |at| dated(at, now));
        events.push(event(at, Fact::OrchestratorStarted));
    }
    if before.running && !after.running {
        events.push(event(now.into(), Fact::OrchestratorStopped));
    }
    for project in after.projects.difference(&before.projects) {
        let project = clean(project);
        events.push(event(now.into(), Fact::ProjectAssigned { project }));
    }
    for project in before.projects.difference(&after.projects) {
        let project = clean(project);
        events.push(event(now.into(), Fact::ProjectReleased { project }));
    }
    events
}
