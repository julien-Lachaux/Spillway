//! Changing how the agents of a project are isolated, in the text of its definition. The rest of
//! the file, its comments and its order stay as they are.

use toml_edit::{DocumentMut, Item, Table, Value};

use super::{agent_settings, validate_toml, Isolation, Level, Problem, Severity, DEFINITION_PATH};

/// The modes this version of Spillway can provide, as the definition names them.
pub const ISOLATIONS: [&str; 3] = [
    Isolation::Standard.name(),
    Isolation::Sandbox.name(),
    Isolation::Container.name(),
];

pub(super) fn problem(code: &str, message: &str, hint: &str) -> Vec<Problem> {
    vec![Problem {
        severity: Severity::Error,
        code: code.into(),
        file: DEFINITION_PATH.into(),
        line: None,
        pointer: "/agents".into(),
        message: message.into(),
        hint: hint.into(),
    }]
}

/// Replace a value, and keep the comment beside it.
pub(super) fn set(item: &mut Item, text: &str) {
    let mut new = Value::from(text);
    if let Some(old) = item.as_value() {
        *new.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(new);
}

/// The definition with `agents.isolation` set to `isolation`, and `agents.image` to `image` when
/// one is given. An image that is already there stays, whatever the mode. Refused when the file, or
/// what it would become, is not valid; for containers, when no image is declared at all.
pub fn set_isolation(
    text: &str,
    isolation: &str,
    image: Option<&str>,
) -> Result<String, Vec<Problem>> {
    // First, so that the problems found are the file's own.
    let settings = agent_settings(text)?;
    // The default does not have to be written.
    if settings.isolation == Isolation::Standard
        && isolation == Isolation::Standard.name()
        && (image.is_none() || image == settings.image())
    {
        return Ok(text.into());
    }
    let mut document: DocumentMut = text.parse().map_err(|_| {
        problem(
            "invalid_toml",
            "the definition cannot be edited",
            "Edit it by hand.",
        )
    })?;
    let agents = document.entry("agents").or_insert_with(|| {
        let mut table = Table::new();
        table.decor_mut().set_prefix("\n");
        Item::Table(table)
    });
    set(&mut agents["isolation"], isolation);
    if let Some(image) = image {
        set(&mut agents["image"], image);
    }
    let changed = document.to_string();
    let settings = agent_settings(&changed)?;
    let undeclared = |p: &Problem| p.code == "agent_image_missing";
    if settings.isolation == Isolation::Container
        && validate_toml(DEFINITION_PATH, &changed, Level::Final)
            .iter()
            .any(undeclared)
    {
        return Err(problem(
            "agent_image_missing",
            "agents in containers need an image, pinned by digest",
            "Give one: registry/path[:tag]@sha256:<digest>.",
        ));
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str =
        "schema_version = 1\nlanguages = [\"C\"] # kept\n\n[project]\nname = \"demo\"\n";

    fn image() -> String {
        format!("docker.io/library/node:22@sha256:{}", "ab".repeat(32))
    }

    #[test]
    fn the_mode_changes_and_the_rest_stays() {
        let on = set_isolation(HEAD, "container", Some(&image())).unwrap();
        assert!(on.starts_with(HEAD), "{on}");
        assert!(on.contains("[agents]\nisolation = \"container\"\n"), "{on}");
        assert_eq!(agent_settings(&on).unwrap().isolation, Isolation::Container);
        let off = set_isolation(&on, "standard", None).unwrap();
        assert_eq!(off, on.replace("\"container\"", "\"standard\""));
        // Back again, with the image that was kept, and once more without a change.
        assert_eq!(set_isolation(&off, "container", None).unwrap(), on);
        assert_eq!(set_isolation(&on, "container", None).unwrap(), on);
        assert_eq!(set_isolation(HEAD, "standard", None).unwrap(), HEAD);
        let commented = off.replace("\"standard\"", "\"standard\" # why");
        let on = set_isolation(&commented, "container", None).unwrap();
        assert!(on.contains("isolation = \"container\" # why\n"), "{on}");
    }

    #[test]
    fn a_sandbox_needs_no_image() {
        let on = set_isolation(HEAD, "sandbox", None).unwrap();
        assert_eq!(agent_settings(&on).unwrap().isolation, Isolation::Sandbox);
        let off = set_isolation(&on, "standard", None).unwrap();
        assert!(off.contains("isolation = \"standard\""), "{off}");
    }

    #[test]
    fn every_way_to_write_the_agents_is_edited() {
        for agents in [
            "agents = { code-review = { enabled = true } }\n",
            "agents.code-review.enabled = true\n",
        ] {
            let text = format!("{agents}{HEAD}");
            let on = set_isolation(&text, "container", Some(&image())).unwrap();
            let isolation = agent_settings(&on).unwrap().isolation;
            assert_eq!(isolation, Isolation::Container, "{on}");
            assert!(on.contains("code-review"), "{on}");
        }
        let role = format!("{HEAD}[agents.roles.dev-back]\nimage = \"{}\"\n", image());
        let on = set_isolation(&role, "container", None).unwrap();
        let settings = agent_settings(&on).unwrap();
        assert_eq!(settings.image_for("dev-back"), Some(image().as_str()));
    }

    #[test]
    fn what_would_not_be_valid_is_refused() {
        let codes = |found: Result<String, Vec<Problem>>| found.unwrap_err()[0].code.clone();
        assert_eq!(
            codes(set_isolation(HEAD, "container", None)),
            "agent_image_missing"
        );
        for (text, mode, image) in [
            (HEAD, "shared", None),
            (HEAD, "container", Some("--privileged")),
            ("not toml [", "standard", None),
            ("schema_version = 1\n", "standard", None),
        ] {
            assert!(set_isolation(text, mode, image).is_err(), "{text} {mode}");
        }
    }
}
