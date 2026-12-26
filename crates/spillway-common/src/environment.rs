//! Results of the `environment.*` read commands (`spec-spillway-env`, section 5). A field that
//! does not apply, or is not known yet, is present with `null`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Local,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Workspaces and agents.
    Dev,
    /// The queue of offloaded runs.
    Runner,
    /// May host a project's orchestrator.
    Orchestrator,
    /// The operator's workstation.
    Sensei,
}

impl Role {
    pub const ALL: [Self; 4] = [Self::Dev, Self::Runner, Self::Orchestrator, Self::Sensei];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Runner => "runner",
            Self::Orchestrator => "orchestrator",
            Self::Sensei => "sensei",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoUpdate {
    Off,
    Patch,
    Minor,
}

impl AutoUpdate {
    pub const ALL: [Self; 3] = [Self::Off, Self::Patch, Self::Minor];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Patch => "patch",
            Self::Minor => "minor",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub max_workspaces: u32,
    /// Highest `max_workspaces` a request may set. Remote environments only.
    pub ceiling: Option<u32>,
    /// Runner role only.
    pub max_runs: Option<u32>,
    pub runs_ceiling: Option<u32>,
    /// The caller owns the settings file.
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub workspaces: Option<u32>,
}

/// Something to know about the environment that blocks nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
}

/// Where a request to the root service stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateState {
    /// Dropped, not seen yet.
    Pending,
    /// Waits for a moment when nothing runs.
    Waiting,
    Done,
    Refused,
    /// Tried and undone.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub version: String,
    pub state: UpdateState,
    pub message: Option<String>,
}

/// `environment.info`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentInfo {
    pub name: String,
    pub kind: Kind,
    pub roles: Option<Vec<Role>>,
    /// Name of the runner this environment offloads its runs to.
    pub runner: Option<String>,
    pub os: Option<String>,
    /// Container engine in use.
    pub engine: Option<String>,
    pub version: String,
    pub domain: String,
    pub url_scheme: String,
    pub limits: Limits,
    pub usage: Usage,
    pub auto_update: Option<AutoUpdate>,
    /// The last update asked for, or made by the service itself.
    pub update: Option<UpdateStatus>,
    pub operator_set: bool,
    pub warnings: Vec<Warning>,
}

/// `environment.stats`: one sample, the client keeps the history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentStats {
    /// Share of all the CPUs in use, 0 to 100.
    pub cpu_percent: f64,
    pub cpus: u32,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    /// UTC, RFC 3339.
    pub sampled_at: String,
}

/// `environment.history`: one point per step that has records; a gap has none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct History {
    /// UTC, RFC 3339.
    pub from: String,
    pub to: String,
    /// Seconds per point, as used: the one asked for may have been raised.
    pub step: u64,
    pub points: Vec<HistoryPoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryPoint {
    /// Start of the step.
    pub time: String,
    pub cpu_percent_mean: f64,
    pub cpu_percent_max: f64,
    pub mem_used_bytes_mean: u64,
    pub mem_used_bytes_max: u64,
}

/// The fixed ids of `environment.check`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckId {
    Settings,
    Engine,
    Proxy,
    Identity,
    /// The runner this `dev` environment is attached to.
    Runner,
    /// The run queue of this environment, itself a runner.
    Queue,
    Isolation,
    Metrics,
    /// Remote environments: whether what the operator approved can be told.
    Approvals,
}

impl CheckId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Engine => "engine",
            Self::Proxy => "proxy",
            Self::Identity => "identity",
            Self::Runner => "runner",
            Self::Queue => "queue",
            Self::Isolation => "isolation",
            Self::Metrics => "metrics",
            Self::Approvals => "approvals",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub id: CheckId,
    pub ok: bool,
    pub message: String,
}

/// `environment.check`. A check that does not apply to the environment is absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckReport {
    pub checks: Vec<Check>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_the_same_in_text_and_json() {
        for role in Role::ALL {
            assert_eq!(serde_json::to_value(role).unwrap(), role.as_str());
        }
        for mode in AutoUpdate::ALL {
            assert_eq!(serde_json::to_value(mode).unwrap(), mode.as_str());
        }
        for id in [
            CheckId::Settings,
            CheckId::Engine,
            CheckId::Proxy,
            CheckId::Identity,
            CheckId::Runner,
            CheckId::Queue,
            CheckId::Isolation,
            CheckId::Metrics,
        ] {
            assert_eq!(serde_json::to_value(id).unwrap(), id.as_str());
        }
    }
}
