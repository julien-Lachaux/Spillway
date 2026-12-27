//! Who signs the commits Spillway makes on the workstation. `spillway-env identity setup` leaves
//! Git without a name on purpose, so that every commit declares its own: here, the operator's.

use std::path::Path;

use serde_json::{json, Map};
use spillway_common::identity::Identity;
use spillway_common::request::Actor;
use spillway_routing::plain;

use crate::client::{self, Environment};
use crate::deploy::{private_folder, state_folder, tool};
use crate::failure::{coded, failed, Failure};

/// The options of `git` that let it commit in `folder`: none when it knows who commits.
pub(crate) fn options(folder: &Path) -> Result<Vec<String>, Failure> {
    options_with(folder, operator)
}

fn options_with(
    folder: &Path,
    operator: impl FnOnce() -> Option<String>,
) -> Result<Vec<String>, Failure> {
    if knows(folder, &[]) {
        return Ok(Vec::new());
    }
    if let Some(name) = operator() {
        let options = vec!["-c".into(), format!("user.name={name}")];
        if knows(folder, &options) {
            return Ok(options);
        }
    }
    Err(coded(
        "git_identity_missing",
        "Git has no name or no e-mail address for your commits on this workstation: the name is \
         SPILLWAY_OPERATOR in environment.conf, or user.name in Git; the address comes from \
         'spillway-env identity setup', or user.email in Git",
    ))
}

/// As a commit does: Git refuses here what it would refuse there.
fn knows(folder: &Path, options: &[String]) -> bool {
    ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"]
        .into_iter()
        .all(|who| tool("git", &with(options, &["var", who]), Some(folder)).is_ok())
}

/// The arguments of `git`, after `options`.
pub(crate) fn with<'a>(options: &'a [String], args: &[&'a str]) -> Vec<&'a str> {
    options
        .iter()
        .map(String::as_str)
        .chain(args.iter().copied())
        .collect()
}

/// The operator's name, as the local environment gives it to their commits.
fn operator() -> Option<String> {
    let args = Map::from_iter([("human".to_string(), json!(true))]);
    let answer = Environment::local()
        .read("identity.show", args, &Actor::Operator)
        .ok()?;
    let name = plain(&client::typed::<Identity>(answer).ok()?.name);
    (!name.trim().is_empty()).then_some(name)
}

/// Whether a commit could be made for `full`, which may not exist yet: the address depends on
/// the forge of the remote, so an empty repository has this one.
pub(crate) fn check(full: &str) -> Result<(), Failure> {
    let folder = state_folder()?.join("identity").join(format!(
        "{}-{}",
        full.replace('/', "--"),
        std::process::id()
    ));
    private_folder(&folder).map_err(|e| failed(e.to_string()))?;
    let url = format!("git@github.com:{full}.git");
    let found = tool("git", &["init", "--quiet"], Some(&folder))
        .and_then(|()| tool("git", &["remote", "add", "origin", &url], Some(&folder)))
        .map_err(|why| coded("git_failed", format!("cannot run git: {why}")))
        .and_then(|()| options(&folder));
    let _ = std::fs::remove_dir_all(&folder);
    found.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository whose own settings hide those of whoever runs the tests.
    fn repository(name: &str, email: &str) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| tool("git", args, Some(folder.path())).unwrap();
        git(&["init", "--quiet"]);
        git(&["config", "user.useConfigOnly", "true"]);
        git(&["config", "user.name", name]);
        git(&["config", "user.email", email]);
        folder
    }

    #[test]
    fn the_name_git_has_is_kept() {
        let folder = repository("Jane", "jane@example.com");
        let asked = || panic!("the environment is not asked");
        assert!(options_with(folder.path(), asked).unwrap().is_empty());
    }

    #[test]
    fn a_missing_name_is_the_operators_or_told() {
        let folder = repository("", "jane@example.com");
        let found = options_with(folder.path(), || Some("Jane Doe".into())).unwrap();
        assert_eq!(found, ["-c", "user.name=Jane Doe"]);
        // Characters Git drops from a name: nothing would be left.
        for name in [None, Some("<>".to_string())] {
            let refused = options_with(folder.path(), || name).unwrap_err();
            assert_eq!(refused.code, "git_identity_missing");
        }
    }

    #[test]
    fn options_come_before_the_command() {
        let options = ["-c".to_string(), "a=b".to_string()];
        assert_eq!(with(&options, &["commit"]), ["-c", "a=b", "commit"]);
    }
}
