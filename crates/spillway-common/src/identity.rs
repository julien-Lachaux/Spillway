//! Results of the `identity.*` commands (`spec-spillway-env`, section 5).

use serde::{Deserialize, Serialize};

/// The variables that give a process its Git identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub struct IdentityVariables {
    pub git_author_name: String,
    pub git_committer_name: String,
    pub spillway_model: String,
}

/// `identity.show`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// `<operator> via Spillway Agent (<model>)`.
    pub name: String,
    pub env: IdentityVariables,
}

/// Whether each forge has an e-mail address. The addresses are never returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emails {
    pub github: bool,
    pub gitlab: bool,
}

/// `identity.status`, and the result of `identity.setup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityStatus {
    pub operator_set: bool,
    pub use_config_only: bool,
    pub emails: Emails,
}
