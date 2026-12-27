//! How the agents of a project are isolated: read from the definition on its default branch, and
//! changed by a pull request ([`crate::proposal`]).

use serde::Serialize;
use spillway_project::definition::{agent_settings, set_isolation, DEFINITION_PATH, ISOLATIONS};

use crate::deploy::{full_name, token};
use crate::failure::{failed, usage, Failure};
use crate::proposal::{
    definition, edit_definition, none_pending, pending, propose, refused, Change, Pending,
};

/// Every branch made here starts with it: this is how a change that waits is recognised.
const BRANCH: &str = "spillway/agents-";

/// The mode of a project, as its default branch declares it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mode {
    pub repository: String,
    /// One of [`ISOLATIONS`]: `standard` is the default.
    pub isolation: &'static str,
    /// The default image of the agents, kept when the mode is `standard`.
    pub image: Option<String>,
    /// `container` cannot be asked for without giving an image.
    pub needs_image: bool,
    /// The project declares commands for its workspaces, which do not run in container mode.
    pub has_up_command: bool,
    pub pending: Option<Pending>,
}

/// The mode of `full`, and the change that waits for a review if there is one.
pub fn read(full: &str) -> Result<Mode, Failure> {
    let full = full_name(full)?;
    let token = token()?;
    let text = definition(&token, full)?;
    mode(full, &text, pending(&token, full, BRANCH)?)
}

/// Ask for another mode by a pull request. `image` is the default image of the agents, pinned by
/// digest: needed for `container` unless the definition has one. `None`: nothing to change.
pub fn change(
    full: &str,
    isolation: &str,
    image: Option<&str>,
) -> Result<Option<Pending>, Failure> {
    let full = full_name(full)?;
    if !ISOLATIONS.contains(&isolation) {
        return Err(usage(format!(
            "the mode is one of: {}",
            ISOLATIONS.join(", ")
        )));
    }
    let token = token()?;
    // Before any clone: a definition or an image that is not valid is refused here.
    let text = definition(&token, full)?;
    if edited(&text, isolation, image)? == text {
        return Ok(None);
    }
    none_pending(&token, full, BRANCH)?;
    let title = match isolation {
        "container" => "chore: run the agents in containers",
        "sandbox" => "chore: run the agents in a sandbox",
        _ => "chore: run the agents under the shared account",
    };
    let body = format!(
        "Sets `agents.isolation` to `{isolation}` in `{DEFINITION_PATH}`. \
         It applies to the agents started once this is merged.\n\nOpened by `spillway project mode`."
    );
    let change = Change {
        kind: "mode",
        branch: &format!("{BRANCH}{isolation}"),
        title,
        body: &body,
        paths: &[DEFINITION_PATH],
    };
    propose(&token, full, &change, |clone| {
        edit_definition(clone, |text| edited(text, isolation, image))
    })
    .map(Some)
}

fn edited(text: &str, isolation: &str, image: Option<&str>) -> Result<String, Failure> {
    set_isolation(text, isolation, image).map_err(|problems| refused(&problems))
}

fn mode(full: &str, text: &str, pending: Option<Pending>) -> Result<Mode, Failure> {
    let settings = agent_settings(text).map_err(|problems| refused(&problems))?;
    let tree: toml::Table =
        toml::from_str(text).map_err(|_| failed("the definition is invalid"))?;
    Ok(Mode {
        repository: full.into(),
        isolation: settings.isolation.name(),
        image: settings.image().map(str::to_string),
        needs_image: set_isolation(text, "container", None).is_err(),
        has_up_command: tree.get("workspace").is_some_and(|w| w.get("up").is_some()),
        pending,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";

    #[test]
    fn the_mode_comes_from_the_definition() {
        let found = mode("acme/demo", TEXT, None).unwrap();
        assert_eq!((found.isolation, found.has_up_command), ("standard", false));
        assert_eq!((found.needs_image, found.pending), (true, None));
        let image = format!("example.com/a@sha256:{}", "0".repeat(64));
        let text = format!(
            "{TEXT}[workspace]\nup = [\"true\"]\n\
             [agents]\nisolation = \"container\"\nimage = \"{image}\"\n"
        );
        let found = mode("acme/demo", &text, None).unwrap();
        assert_eq!((found.isolation, found.has_up_command), ("container", true));
        assert_eq!((found.image, found.needs_image), (Some(image), false));
        let refused = mode("acme/demo", "languages = 3", None).unwrap_err();
        assert_eq!(refused.code, "definition_refused");
    }
}
