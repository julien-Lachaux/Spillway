//! Results of the `workspace.*`, `worktree.*` and `route.*` commands (`spec-spillway-env`,
//! sections 5 and 11). A field that does not apply is present with `null`.

use serde::{Deserialize, Serialize};

/// Stored state of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceState {
    /// An `up` is in progress.
    Starting,
    Running,
    /// Ready, but no container runs.
    Stopped,
    Failed,
    Removing,
}

impl WorkspaceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Removing => "removing",
        }
    }
}

/// Where a start (`workspace.up`) is. A project with neither a `workspace.up` command nor declared
/// containers has the first step only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartStep {
    /// The worktree is being made.
    Worktree,
    /// The project's command or declared containers start, then are audited.
    Containers,
    /// The route is written and the URL waited for.
    Route,
    /// A step added by a newer `spillway-env`. Only ever read, never sent.
    #[serde(other)]
    Unrecognised,
}

/// Why a workspace failed. `code` is one of the contract's error codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ContainerCount {
    pub running: u32,
    pub total: u32,
}

/// A container limit above the applicable one, found by the last posture audit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitWarning {
    pub code: String,
    pub container: String,
    /// Number of the criterion in section 9 of the container engine spec.
    pub criterion: u8,
    /// `cpus`, `memory` (bytes) or `pids`.
    pub resource: String,
    pub value: f64,
    pub limit: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub slug: String,
    /// `[<group>/]<project>`.
    pub project: String,
    pub branch: String,
    pub worktree: String,
    /// `null`: the project declares no `workspace.up`.
    pub url: Option<String>,
    pub state: WorkspaceState,
    /// The step of the start in progress (`starting`), or the one a start stopped at (`failed`);
    /// else `null`. Absent from the answers of an older `spillway-env`.
    #[serde(default)]
    pub step: Option<StartStep>,
    pub error: Option<WorkspaceError>,
    pub containers: ContainerCount,
    pub warnings: Vec<LimitWarning>,
    pub created_at: String,
    pub created_by: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LimitOrigin {
    Project,
    Environment,
}

/// The applicable limits of a workspace's containers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplicableLimits {
    pub cpus: f64,
    /// `<n>k`, `<n>m` or `<n>g`.
    pub memory: String,
    pub pids: u32,
    /// `project` as soon as the project declares one of the three.
    pub origin: LimitOrigin,
}

/// One container of `workspace.stats`. The measures are `null` when it does not run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContainerUsage {
    pub name: String,
    pub state: String,
    pub cpu_percent: Option<f64>,
    pub mem_bytes: Option<u64>,
    pub mem_limit_bytes: Option<u64>,
    pub pids: Option<u64>,
    pub limits: Option<ApplicableLimits>,
}

/// One line of `workspace.logs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub container: String,
    pub time: String,
    pub text: String,
}

/// One entry of `worktree.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub path: String,
    pub project: String,
    pub branch: Option<String>,
    pub workspace: Option<String>,
    /// The clone itself.
    pub main: bool,
    pub dirty: bool,
    /// `null`: Git could not tell; the worktree then counts as dirty.
    pub dirty_files: Option<u32>,
    /// `null` without an upstream.
    pub ahead: Option<u32>,
}

/// One entry of `route.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// HTTP host name. `null` for a file without one.
    pub host: Option<String>,
    pub url: Option<String>,
    pub workspace: Option<String>,
    pub status: Option<u16>,
    pub responds: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_step_is_optional_and_open_to_newer_ones() {
        let older = r#"{"slug":"demo-feat","project":"demo","branch":"feat","worktree":"/w",
            "url":null,"state":"starting","error":null,"containers":{"running":0,"total":0},
            "warnings":[],"created_at":"2026-12-01T00:00:00Z","created_by":"operator"}"#;
        let mut workspace: Workspace = serde_json::from_str(older).unwrap();
        assert_eq!(workspace.step, None);
        workspace.step = Some(StartStep::Containers);
        let line = serde_json::to_string(&workspace).unwrap();
        assert!(line.contains(r#""step":"containers""#), "{line}");
        let newer = line.replace("containers\",\"error", "later\",\"error");
        let newer: Workspace = serde_json::from_str(&newer).unwrap();
        assert_eq!(newer.step, Some(StartStep::Unrecognised));
    }
}
