//! How a project's agents run: `agents.isolation` and the image of each role.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{validate_toml, Level, Problem, Severity, DEFINITION_PATH, TO_BE_DECIDED};

/// `agents.isolation`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Isolation {
    /// Under the shared account of the agents.
    #[default]
    Standard,
    /// The programs of the environment, confined.
    Sandbox,
    /// One container per agent.
    Container,
}

impl Isolation {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Sandbox, Self::Container];

    /// As the definition names it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Sandbox => "sandbox",
            Self::Container => "container",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentSettings {
    pub isolation: Isolation,
    image: Option<String>,
    /// `None`: the role is declared, its image still to be decided.
    role_images: BTreeMap<String, Option<String>>,
}

impl AgentSettings {
    /// The project's default image.
    pub fn image(&self) -> Option<&str> {
        self.image.as_deref()
    }

    /// The image of the agents of `role`: the role's own, else the project's default.
    pub fn image_for(&self, role: &str) -> Option<&str> {
        self.role_images.get(role).unwrap_or(&self.image).as_deref()
    }
}

/// The settings of a definition, or the errors that make it unusable. A role whose image is still
/// to be decided has none: it does not fall back to the default.
pub fn agent_settings(text: &str) -> Result<AgentSettings, Vec<Problem>> {
    let problems = validate_toml(DEFINITION_PATH, text, Level::Draft);
    if problems.iter().any(|p| p.severity == Severity::Error) {
        return Err(problems);
    }
    // Valid at the draft level: it parses.
    let Ok(tree) = toml::from_str::<Value>(text) else {
        return Err(problems);
    };
    let agents = &tree["agents"];
    let image_of = |value: &Value| {
        value
            .as_str()
            .filter(|text| *text != TO_BE_DECIDED)
            .map(str::to_string)
    };
    Ok(AgentSettings {
        isolation: agents["isolation"]
            .as_str()
            .and_then(Isolation::named)
            .unwrap_or_default(),
        image: image_of(&agents["image"]),
        role_images: agents["roles"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(role, entry)| (role.clone(), image_of(&entry["image"])))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "schema_version = 1\nlanguages = [\"Rust\"]\n[project]\nname = \"demo\"\n";

    fn settings(agents: &str) -> Result<AgentSettings, Vec<Problem>> {
        agent_settings(&format!("{HEAD}{agents}"))
    }

    fn codes(level: Level, agents: &str) -> Vec<String> {
        validate_toml(DEFINITION_PATH, &format!("{HEAD}{agents}"), level)
            .into_iter()
            .filter(|p| p.severity == Severity::Error)
            .map(|p| p.code)
            .collect()
    }

    #[test]
    fn a_role_image_replaces_the_default() {
        let digest = "0123456789abcdef".repeat(4);
        let node = format!("docker.io/library/node:22@sha256:{digest}");
        let rust = format!("registry.example.com:5000/team/rust:1@sha256:{digest}");
        let found = settings(&format!(
            "[agents]\nisolation = \"container\"\nimage = \"{node}\"\n\
             code-review = {{ enabled = true }}\n\
             [agents.roles.back-dev]\nimage = \"{rust}\"\n\
             [agents.roles.front-dev]\nimage = \"to-be-decided\"\n",
        ))
        .unwrap();
        assert_eq!(found.isolation, Isolation::Container);
        assert_eq!(found.image_for("back-dev"), Some(rust.as_str()));
        assert_eq!(found.image_for("code-review"), Some(node.as_str()));
        assert_eq!(found.image_for("front-dev"), None);
    }

    #[test]
    fn standard_is_the_default() {
        assert_eq!(settings("").unwrap(), AgentSettings::default());
        for mode in Isolation::ALL {
            let agents = format!("[agents]\nisolation = \"{}\"\n", mode.name());
            assert_eq!(settings(&agents).unwrap().isolation, mode);
        }
    }

    #[test]
    fn hostile_or_incomplete_settings_are_refused() {
        for bad in [
            "isolation = \"maybe\"",
            // The former name of `standard`.
            "isolation = \"shared\"",
            "isolation = { enabled = true }",
            "image = \"alpine\"",
            // A tag alone: what it names can change.
            "image = \"docker.io/library/node:22\"",
            "roles = { back-dev = { image = \"docker.io/library/node:22\" } }",
            "image = \"--privileged\"",
            "image = \"dir:/tmp/image\"",
            "roles = { back-dev = {} }",
            "roles = { back-dev = { image = \"docker.io/a/b\", user = \"root\" } }",
        ] {
            assert!(settings(&format!("[agents]\n{bad}\n")).is_err(), "{bad}");
        }
    }

    #[test]
    fn containers_need_an_image_to_be_final() {
        let none = "[agents]\nisolation = \"container\"\n";
        assert_eq!(codes(Level::Draft, none), Vec::<String>::new());
        assert_eq!(codes(Level::Final, none), ["agent_image_missing"]);
        let pinned = format!(
            "{none}image = \"docker.io/library/node@sha256:{}\"\n",
            "0123456789abcdef".repeat(4)
        );
        assert_eq!(codes(Level::Final, &pinned), Vec::<String>::new());
    }
}
