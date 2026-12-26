//! How the agents of a project are isolated: read from the definition on its default branch, and
//! changed by a pull request, so that the change is reviewed like any other. The clone and the
//! push use the operator's own Git access; the token only reads GitHub and opens the request.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use spillway_project::definition::{
    agent_settings, set_isolation, Problem, Severity, DEFINITION_PATH, ISOLATIONS, MAX_BYTES,
};
use spillway_routing::plain;

use crate::deploy::{full_name, private_folder, state_folder, token, tool};
use crate::failure::{coded, failed, usage, Failure};
use crate::github::{self, Token};

/// Every branch made here starts with it: this is how a change that waits is recognised.
const BRANCH: &str = "spillway/agents-";
const MAX_LISTED: usize = 3;

/// A pull request that changes the mode and is still open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pending {
    pub number: u64,
    pub title: String,
    pub url: String,
}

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
    mode(full, &text, pending(&token, full)?)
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
    if let Some(waiting) = pending(&token, full)? {
        return Err(coded(
            "change_pending",
            format!(
                "a change of the mode already waits for a review: merge or close {}",
                waiting.url
            ),
        ));
    }
    let answer = github::get(&token, &format!("/repos/{full}")).map_err(failed)?;
    let base = answer.body["default_branch"]
        .as_str()
        .filter(|_| answer.status == 200)
        .ok_or_else(|| failed(answer.why()))?;

    // Another name each time: a branch left by a closed pull request is never overwritten.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let branch = format!("{BRANCH}{isolation}-{now}");
    let title = match isolation {
        "container" => "chore: run the agents in containers",
        "sandbox" => "chore: run the agents in a sandbox",
        _ => "chore: run the agents under the shared account",
    };
    let folder = state_folder()?.join("mode").join(full.replace('/', "--"));
    clean(&folder)?;
    let pushed = push(full, &folder, &branch, title, isolation, image);
    let cleaned = clean(&folder);
    pushed?;
    cleaned?;
    let body = format!(
        "Sets `agents.isolation` to `{isolation}` in `{DEFINITION_PATH}`. \
         It applies to the agents started once this is merged.\n\nOpened by `spillway project mode`."
    );
    let (number, title) = github::open_pull_request(&token, full, &branch, base, title, &body)
        .map_err(|why| {
            coded(
                "pull_request_failed",
                format!(
                    "the branch {branch} is pushed, but its pull request cannot be opened: {why}"
                ),
            )
        })?;
    Ok(Some(request(full, number, title)))
}

fn clean(folder: &Path) -> Result<(), Failure> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(failed(format!("cannot clean up: {e}")))
        }
        _ => Ok(()),
    }
}

/// The change, on a new branch made in a temporary clone.
fn push(
    full: &str,
    folder: &Path,
    branch: &str,
    message: &str,
    isolation: &str,
    image: Option<&str>,
) -> Result<(), Failure> {
    if let Some(parent) = folder.parent() {
        private_folder(parent).map_err(|e| failed(e.to_string()))?;
    }
    let target = folder
        .to_str()
        .ok_or_else(|| failed("the state folder has an unusual name"))?;
    let url = format!("git@github.com:{full}.git");
    tool(
        "git",
        &["clone", "--quiet", "--depth", "1", "--", &url, target],
        None,
    )
    .map_err(|why| {
        coded(
            "git_failed",
            format!("cannot clone with your Git access: {why}"),
        )
    })?;
    edit(folder, isolation, image)?;
    commit(folder, branch, message)?;
    tool("git", &["push", "--quiet", "origin", "HEAD"], Some(folder))
        .map_err(|why| coded("git_failed", format!("cannot push: {why}")))
}

/// The changed definition, committed on `branch`. It stays on this workstation: a failure here is
/// not one of reaching GitHub.
fn commit(folder: &Path, branch: &str, message: &str) -> Result<(), Failure> {
    let git = |args: &[&str]| tool("git", args, Some(folder));
    git(&["switch", "--quiet", "--create", branch])
        .and_then(|()| git(&["commit", "--quiet", "-m", message, "--", DEFINITION_PATH]))
        .map_err(|why| coded("git_commit_failed", format!("cannot commit: {why}")))
}

/// Change the definition of the clone. A repository could hold a link there, which would have
/// another file of the workstation written: only a real file in a real folder is.
fn edit(clone: &Path, isolation: &str, image: Option<&str>) -> Result<(), Failure> {
    let cannot = |e: std::io::Error| failed(format!("cannot change {DEFINITION_PATH}: {e}"));
    let file = clone.join(DEFINITION_PATH);
    let folder = file.parent().unwrap_or(clone);
    let real = folder.symlink_metadata().map_err(cannot)?.is_dir()
        && file.symlink_metadata().map_err(cannot)?.is_file();
    if !real {
        return Err(failed(format!("{DEFINITION_PATH} is not a regular file")));
    }
    let text = std::fs::read_to_string(&file).map_err(cannot)?;
    std::fs::write(&file, edited(&text, isolation, image)?).map_err(cannot)
}

fn edited(text: &str, isolation: &str, image: Option<&str>) -> Result<String, Failure> {
    set_isolation(text, isolation, image).map_err(|problems| refused(&problems))
}

fn refused(problems: &[Problem]) -> Failure {
    let said: Vec<_> = problems
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .take(MAX_LISTED)
        .map(|p| plain(&format!("{}: {} {}", p.pointer, p.message, p.hint)))
        .collect();
    coded(
        "definition_refused",
        format!("{DEFINITION_PATH} is refused: {}", said.join("; ")),
    )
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

/// The definition of the default branch.
fn definition(token: &Token, full: &str) -> Result<String, Failure> {
    let path = format!("/repos/{full}/contents/{DEFINITION_PATH}");
    let answer = github::get(token, &path).map_err(failed)?;
    if answer.status == 404 {
        return Err(coded(
            "definition_missing",
            format!(
                "the default branch of {full} has no {DEFINITION_PATH}, or the app has no access to it"
            ),
        ));
    }
    if answer.status != 200 {
        return Err(failed(answer.why()));
    }
    // A link is answered with another type, a folder with a list.
    Some(&answer.body)
        .filter(|body| body["type"] == "file" && body["encoding"] == "base64")
        .and_then(|body| decode(body["content"].as_str()?))
        .filter(|bytes| bytes.len() <= MAX_BYTES)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| failed(format!("{DEFINITION_PATH} is not a readable text file")))
}

/// Base64 as GitHub writes it, on several lines.
fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|c| !matches!(c, b'\n' | b'\r' | b'=')) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(bytes)
}

fn request(full: &str, number: u64, title: String) -> Pending {
    Pending {
        number,
        title,
        // Built here: an address of the answer could lead elsewhere.
        url: format!("https://github.com/{full}/pull/{number}"),
    }
}

/// The open pull request made by [`change`]. One from a fork is somebody else's.
fn pending(token: &Token, full: &str) -> Result<Option<Pending>, Failure> {
    let path = format!("/repos/{full}/pulls?state=open&per_page=100");
    let answer = github::get(token, &path).map_err(failed)?;
    let list = answer
        .body
        .as_array()
        .filter(|_| answer.status == 200)
        .ok_or_else(|| failed(answer.why()))?;
    Ok(list.iter().find_map(|pull| waiting(full, pull)))
}

fn waiting(full: &str, pull: &Value) -> Option<Pending> {
    let head = &pull["head"];
    let ours = head["ref"].as_str()?.starts_with(BRANCH)
        && head["repo"]["full_name"]
            .as_str()?
            .eq_ignore_ascii_case(full);
    let title = plain(pull["title"].as_str().unwrap_or_default());
    ours.then_some(request(full, pull["number"].as_u64()?, title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEXT: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";

    #[test]
    fn base64_is_read_on_several_lines() {
        assert_eq!(decode("aMOp\nIQ==\n").unwrap(), "hé!".as_bytes());
        assert_eq!(decode("++//").unwrap(), [0xfb, 0xef, 0xff]);
        assert!(decode("a-b_").is_none());
    }

    #[test]
    fn a_commit_that_fails_is_not_a_failure_to_reach_github() {
        let clone = tempfile::tempdir().unwrap();
        tool("git", &["init", "--quiet"], Some(clone.path())).unwrap();
        // Nothing to commit: refused whatever the identity of whoever runs the tests.
        let refused = commit(clone.path(), "spillway/agents-test", "chore: test").unwrap_err();
        assert_eq!(refused.code, "git_commit_failed");
    }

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

    #[test]
    fn a_change_that_waits_is_one_of_this_repository() {
        let pull = |branch: &str, repo: &str| {
            json!({"number": 7, "title": "t\u{1b}[31m",
                "head": {"ref": branch, "repo": {"full_name": repo}}})
        };
        let found = waiting("acme/demo", &pull("spillway/agents-shared-1", "Acme/demo")).unwrap();
        assert_eq!(found.url, "https://github.com/acme/demo/pull/7");
        assert!(!found.title.contains('\u{1b}'));
        for other in [
            pull("spillway/agents-shared-1", "eve/demo"),
            pull("feature", "acme/demo"),
            json!({"head": {"ref": "spillway/agents-shared-1", "repo": null}}),
        ] {
            assert_eq!(waiting("acme/demo", &other), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_written_through() {
        let clone = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("project.toml");
        std::fs::write(
            &victim,
            TEXT.to_string() + "[agents]\nisolation = \"container\"\n",
        )
        .unwrap();
        let before = std::fs::read_to_string(&victim).unwrap();
        let folder = clone.path().join(".spillway");
        std::os::unix::fs::symlink(outside.path(), &folder).unwrap();
        assert!(edit(clone.path(), "standard", None).is_err());
        std::fs::remove_file(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&victim, folder.join("project.toml")).unwrap();
        assert!(edit(clone.path(), "standard", None).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), before);
    }
}
