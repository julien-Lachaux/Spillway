//! What is known of one environment, as the view receives it: the answers of the contract, or
//! the last known ones.

use serde::{Deserialize, Serialize};
use spillway_common::environment::{Check, EnvironmentInfo, EnvironmentStats, Role};
use spillway_common::group::Group;
use spillway_common::repository::Repository;
use spillway_common::workspace::Workspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    /// Unreachable: what is shown is the last known data, if any.
    Stale,
    /// This workstation, without a `spillway-env` of its own, that never answered: nothing is wrong.
    Absent,
    Incompatible,
    Error,
    /// Listed by address only, without a confirmed host key.
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// `None` only when unconfirmed.
    pub name: Option<String>,
    pub address: Option<String>,
    /// The pinned SSH host key of a remote environment.
    #[serde(default)]
    pub fingerprint: Option<String>,
    pub status: Status,
    pub reason: Option<String>,
    /// The code of that reason, for the view to word it.
    #[serde(default)]
    pub code: Option<String>,
    pub version: Option<String>,
    pub last_contact: Option<String>,
    pub info: Option<EnvironmentInfo>,
    pub stats: Option<EnvironmentStats>,
    pub checks: Option<Vec<Check>>,
    pub repositories: Option<Vec<Repository>>,
    /// `None`: not read.
    #[serde(default)]
    pub groups: Option<Vec<Group>>,
    /// It answered that its `spillway-env` does not know the groups.
    #[serde(default)]
    pub groups_unsupported: bool,
    /// Projects whose deploy key was refused when last checked, and has not changed since.
    #[serde(default)]
    pub revoked_keys: Vec<String>,
    pub workspaces: Option<Vec<Workspace>>,
    /// The commands that wait for the operator's approval; `None` when not known.
    #[serde(default)]
    pub approvals: Option<Vec<Unapproved>>,
}

/// A command that is not launched until the operator approves it, with the files it covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unapproved {
    pub project: String,
    pub command: String,
    /// The workspaces that declare it so; none when it comes from the clone alone.
    pub workspaces: Vec<String>,
    pub fingerprint: String,
}

impl Snapshot {
    /// The name, or the address when there is none.
    pub fn label(&self) -> &str {
        self.name
            .as_deref()
            .or(self.address.as_deref())
            .unwrap_or("?")
    }

    /// An environment whose roles are not known is taken to run workspaces.
    pub fn has_role(&self, role: Role) -> bool {
        if self.status == Status::Absent {
            return false;
        }
        match self.info.as_ref().and_then(|i| i.roles.as_ref()) {
            Some(roles) => roles.contains(&role),
            None => role == Role::Dev,
        }
    }
}
