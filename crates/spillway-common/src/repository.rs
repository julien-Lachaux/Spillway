//! Results of the `repo.*` commands (`spec-spillway-env`, section 5).

use serde::{Deserialize, Serialize};

/// The deploy key of a repository. Only its fingerprint: a private key never leaves its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployKey {
    pub fingerprint: Option<String>,
    /// `repo.check` and `repo.clone` only.
    #[serde(flatten)]
    pub access: Option<Access>,
}

/// What the forge accepts, tested now. `None`: could not be tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub read: Option<bool>,
    pub write: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    /// `[<group>/]<project>`.
    pub project: String,
    /// Host name of the forge.
    pub forge: String,
    /// The clone.
    pub dir: String,
    /// `<forge>/<owner>/<repo>`, the forge by its short name (`github`, `gitlab`).
    pub remote: String,
    pub default_branch: Option<String>,
    pub key: DeployKey,
    pub has_up_command: bool,
    /// The Spillway version pinned by the project.
    pub min_version: Option<String>,
    /// UTC, RFC 3339.
    pub last_fetch: Option<String>,
}

/// `repo.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryList {
    pub repositories: Vec<Repository>,
}

/// `repo.prepare`: what to register on the forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedKey {
    pub project: String,
    pub public_key: String,
    pub fingerprint: String,
    pub key_title: String,
    /// Whether the forge already accepts the key.
    pub read: bool,
    /// With `rotate`: the key to delete on the forge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_fingerprint: Option<String>,
}

/// `repo.remove`: the key to delete on the forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedRepository {
    pub project: String,
    pub fingerprint: Option<String>,
}
