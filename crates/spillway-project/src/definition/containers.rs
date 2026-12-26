//! The containers a project declares for its workspaces (`workspace.containers`), for a project
//! whose agents are isolated.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::{validate_toml, Level, Problem, Severity, DEFINITION_PATH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeAccess {
    ReadOnly,
    ReadWrite,
}

/// One entry of `workspace.containers`, as the schema describes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkspaceContainer {
    /// `to-be-decided` in a draft.
    pub image: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub port: Option<u16>,
    pub worktree: Option<WorktreeAccess>,
    /// The name of a volume, and its folder in the container.
    #[serde(default)]
    pub volumes: BTreeMap<String, String>,
    #[serde(default)]
    pub tmpfs: Vec<String>,
    pub user: Option<String>,
    /// Without the `CAP_` prefix.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

/// The containers of a definition by name, none when it declares none, or the errors that make it
/// unusable.
pub fn workspace_containers(
    text: &str,
) -> Result<BTreeMap<String, WorkspaceContainer>, Vec<Problem>> {
    let problems = validate_toml(DEFINITION_PATH, text, Level::Draft);
    if problems.iter().any(|p| p.severity == Severity::Error) {
        return Err(problems);
    }
    // Valid at the draft level: it parses, and has the shape of the schema.
    let Ok(tree) = toml::from_str::<Value>(text) else {
        return Err(problems);
    };
    match tree["workspace"].get("containers") {
        None => Ok(BTreeMap::new()),
        Some(containers) => serde_json::from_value(containers.clone()).map_err(|_| problems),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";
    const ISOLATED: &str = "[agents]\nisolation = \"container\"\n";

    fn image() -> String {
        format!("example.com/node:22@sha256:{}", "0a".repeat(32))
    }

    fn definition(more: &str) -> String {
        format!("{HEAD}{}", more.replace("IMAGE", &image()))
    }

    fn codes(level: Level, more: &str) -> Vec<String> {
        validate_toml(DEFINITION_PATH, &definition(more), level)
            .into_iter()
            .map(|p| p.code)
            .collect()
    }

    #[test]
    fn the_containers_are_read_as_declared() {
        assert_eq!(workspace_containers(HEAD).unwrap(), BTreeMap::new());
        let found = workspace_containers(&definition(
            "[workspace.containers.app]\nimage = \"IMAGE\"\ncommand = [\"npm\", \"start\"]\n\
             port = 3000\nworktree = \"read-write\"\nenv = { NODE_ENV = \"development\" }\n\
             [workspace.containers.db]\nimage = \"IMAGE\"\nuser = \"0:0\"\n\
             volumes = { data = \"/var/lib/data\" }\ntmpfs = [\"/run\"]\n\
             capabilities = [\"CHOWN\"]\n",
        ))
        .unwrap();
        let app = &found["app"];
        assert_eq!(app.command, ["npm", "start"]);
        assert_eq!(app.port, Some(3000));
        assert_eq!(app.worktree, Some(WorktreeAccess::ReadWrite));
        assert_eq!(app.env["NODE_ENV"], "development");
        let db = &found["db"];
        assert_eq!((db.port, db.worktree), (None, None));
        assert_eq!(db.volumes["data"], "/var/lib/data");
        assert_eq!(
            (&db.tmpfs[..], &db.capabilities[..]),
            (&["/run".to_string()][..], &["CHOWN".to_string()][..])
        );
        assert_eq!(db.image, image());
    }

    #[test]
    fn what_reaches_beyond_the_workspace_cannot_be_declared() {
        for bad in [
            "privileged = true",
            "network = \"host\"",
            "devices = [\"/dev/kvm\"]",
            "capabilities = [\"SYS_ADMIN\"]",
            "volumes = { \"/etc\" = \"/etc\" }",
            "volumes = { data = \"/a/../etc\" }",
            "volumes = { data = \"relative\" }",
            "tmpfs = [\"/\"]",
            "worktree = \"/home\"",
            "user = \"--privileged\"",
            "env = { SPILLWAY_WORKSPACE_URL = \"x\" }",
            "port = 0",
            "restart = \"always\"",
        ] {
            let text = definition(&format!(
                "[workspace.containers.app]\nimage = \"IMAGE\"\n{bad}\n"
            ));
            assert!(workspace_containers(&text).is_err(), "{bad}");
        }
        for bad in ["App", "a_b", "-a", "a-", "a.b"] {
            let text = definition(&format!(
                "[workspace.containers.\"{bad}\"]\nimage = \"IMAGE\"\n"
            ));
            assert!(workspace_containers(&text).is_err(), "{bad}");
        }
        let tag = format!("{HEAD}[workspace.containers.app]\nimage = \"example.com/node:22\"\n");
        assert!(workspace_containers(&tag).is_err());
    }

    #[test]
    fn one_container_serves_the_url() {
        let agents = format!("{ISOLATED}image = \"IMAGE\"\n");
        let one = format!("{agents}[workspace.containers.app]\nimage = \"IMAGE\"\nport = 80\n");
        assert_eq!(codes(Level::Final, &one), [""; 0]);
        let two = format!("{one}[workspace.containers.api]\nimage = \"IMAGE\"\nport = 81\n");
        assert_eq!(codes(Level::Final, &two), ["workspace_port"]);
        let none = format!("{agents}[workspace.containers.app]\nimage = \"IMAGE\"\n");
        assert_eq!(codes(Level::Final, &none), ["workspace_port"]);
        assert_eq!(codes(Level::Draft, &none), [""; 0]);
    }

    #[test]
    fn what_the_mode_does_not_use_is_a_warning() {
        let shared = "[workspace.containers.app]\nimage = \"IMAGE\"\nport = 80\n";
        assert_eq!(codes(Level::Final, shared), ["workspace_containers_unused"]);
        let sandbox = format!("[agents]\nisolation = \"sandbox\"\nimage = \"IMAGE\"\n{shared}");
        assert_eq!(codes(Level::Final, &sandbox), ["agent_image_unused"]);
        let up = format!("{ISOLATED}image = \"IMAGE\"\n[workspace]\nup = [\"make\"]\n");
        assert!(codes(Level::Final, &up).contains(&"workspace_up_unused".to_string()));
    }
}
