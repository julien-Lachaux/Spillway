//! Results of the `repo.*` commands (`spec-spillway-env`, section 5).

use serde::{Deserialize, Deserializer, Serialize};

/// The deploy key of a repository. Only its fingerprint: a private key never leaves its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployKey {
    pub fingerprint: Option<String>,
    /// `repo.check` and `repo.clone` only: elsewhere `read` and `write` are left out.
    #[serde(flatten, deserialize_with = "tested")]
    pub access: Option<Access>,
}

/// What the forge accepts, tested now. `None`: could not be tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub read: Option<bool>,
    pub write: Option<bool>,
}

/// A flattened `Option` would be `Some` even without its keys: only `read` or `write` being
/// there, `null` included, says that the key was tested.
fn tested<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Access>, D::Error> {
    /// `None`: left out. `Some(None)`: `null`.
    fn there<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<bool>>, D::Error> {
        Option::deserialize(d).map(Some)
    }
    #[derive(Deserialize)]
    struct Keys {
        #[serde(default, deserialize_with = "there")]
        read: Option<Option<bool>>,
        #[serde(default, deserialize_with = "there")]
        write: Option<Option<bool>>,
    }
    let keys = Keys::deserialize(deserializer)?;
    Ok(
        (keys.read.is_some() || keys.write.is_some()).then(|| Access {
            read: keys.read.flatten(),
            write: keys.write.flatten(),
        }),
    )
}

/// Which agents of a project run only in a sandbox or a container (`spec-hostile-agent`, section
/// "When isolation is required"). The environment decides, never the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationRequired {
    Never,
    /// Those of a task at the level the operator validates.
    TopLevel,
    Always,
}

impl IsolationRequired {
    pub fn applies(self, top_level: bool) -> bool {
        match self {
            Self::Never => false,
            Self::TopLevel => top_level,
            Self::Always => true,
        }
    }

    /// Why an agent of `project` in the standard mode is refused, and what to do about it.
    pub fn refusal(self, project: &str) -> String {
        let isolate = "set `agents.isolation` in .spillway/project.toml (`spillway project mode \
                       <owner/repo> sandbox`) and merge the change into the base branch";
        match self {
            Self::Always => format!(
                "{project} is not trusted on this environment: its agents must run in a sandbox or \
                 a container. To go on, {isolate}. If you trust its code, the operator can \
                 declare the repository trusted there instead (`spillway-env trust add`)"
            ),
            _ => format!(
                "{project} has a task at the level the operator validates, on an environment that \
                 is shared with other projects or roles: the agent must run in a sandbox or a \
                 container. To go on, {isolate}"
            ),
        }
    }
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
    /// `None`: an environment too old to tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation_required: Option<IsolationRequired>,
}

/// `repo.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryList {
    pub repositories: Vec<Repository>,
}

impl RepositoryList {
    /// The clone an orchestrator means by `name`: it names a project without its group. Two groups
    /// may each have a project of that name, and nothing says which one is meant: the error lists
    /// them.
    pub fn called(self, name: &str) -> Result<Option<Repository>, String> {
        let mut found: Vec<Repository> = self
            .repositories
            .into_iter()
            .filter(|r| r.project.rsplit('/').next() == Some(name))
            .collect();
        if found.len() > 1 {
            let all: Vec<_> = found.iter().map(|r| r.project.as_str()).collect();
            return Err(format!(
                "several projects are named {name} there ({}): an orchestrator cannot tell them \
                 apart, keep one",
                all.join(", ")
            ));
        }
        Ok(found.pop())
    }
}

/// Where the list of trusted repositories is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustSource {
    /// `SPILLWAY_TRUSTED_REPOS`, in the settings of the environment.
    Settings,
    /// The folder of the operator account.
    Operator,
}

/// `trust.list`, and the list after `trust.add` and `trust.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedRepositories {
    /// `<host of the forge>/<owner>/<repo>`, as written: case is ignored.
    pub repositories: Vec<String>,
    pub source: TrustSource,
    /// Whether the agents of a trusted repository must still be isolated for a task at the top
    /// level. `None` under the operator account, which cannot look at the projects.
    pub shared: Option<bool>,
    /// Why the list cannot be used: nothing is trusted then.
    pub problem: Option<String>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn read_back(key: Value) -> (DeployKey, Value) {
        let read: DeployKey = serde_json::from_value(key).unwrap();
        let written = serde_json::to_value(&read).unwrap();
        (read, written)
    }

    #[test]
    fn a_name_without_a_group_means_one_clone_or_none() {
        let list = |projects: &[&str]| -> RepositoryList {
            let clone = |project: &&str| {
                json!({"project": project, "forge": "github.com", "dir": "/r",
                       "remote": "github/acme/demo", "default_branch": null,
                       "key": {"fingerprint": null}, "has_up_command": false,
                       "min_version": null, "last_fetch": null})
            };
            let all: Vec<Value> = projects.iter().map(clone).collect();
            serde_json::from_value(json!({ "repositories": all })).unwrap()
        };
        let called =
            |projects: &[&str]| list(projects).called("demo").map(|r| r.map(|r| r.project));
        assert_eq!(called(&["demo", "a/demo-2"]), Ok(Some("demo".into())));
        assert_eq!(called(&["a/demo", "demo-2"]), Ok(Some("a/demo".into())));
        assert_eq!(called(&["demo/other"]), Ok(None));
        assert!(called(&["a/demo", "demo"])
            .unwrap_err()
            .contains("(a/demo, demo)"));
    }

    /// `repo.list`: the contract leaves `key.read` and `key.write` out, so they stay out.
    #[test]
    fn a_key_that_was_not_tested_has_no_read_and_write() {
        for key in [
            json!({"fingerprint": "SHA256:x"}),
            json!({"fingerprint": null}),
        ] {
            let (read, written) = read_back(key.clone());
            assert_eq!(read.access, None, "{key}");
            assert_eq!(written, key);
        }
    }

    /// `repo.check` and `repo.clone`: `null` says that it could not be tested.
    #[test]
    fn a_tested_key_keeps_read_and_write_even_when_null() {
        for (read, write) in [
            (json!(true), json!(false)),
            (json!(true), Value::Null),
            (Value::Null, Value::Null),
        ] {
            let key = json!({"fingerprint": "SHA256:x", "read": read, "write": write});
            let (typed, written) = read_back(key.clone());
            assert!(typed.access.is_some(), "{key}");
            assert_eq!(written, key);
        }
    }

    #[test]
    fn a_value_of_another_type_is_refused() {
        let key = json!({"fingerprint": null, "read": "yes", "write": true});
        assert!(serde_json::from_value::<DeployKey>(key).is_err());
    }
}
