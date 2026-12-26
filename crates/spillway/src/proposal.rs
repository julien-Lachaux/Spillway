//! A change of the definition of a project, asked for by a pull request so that it is reviewed like
//! any other. The clone and the push use the operator's own Git access; the token only reads GitHub
//! and opens the request.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use spillway_project::definition::{Problem, Severity, DEFINITION_PATH, MAX_BYTES};
use spillway_routing::plain;

use crate::deploy::{private_folder, state_folder, tool};
use crate::failure::{coded, failed, Failure};
use crate::github::{self, Token};

const MAX_LISTED: usize = 3;

/// A pull request made here that is still open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pending {
    pub number: u64,
    pub title: String,
    pub url: String,
}

/// What to ask for. Every text is Spillway's own: nothing read in a repository goes in them.
pub struct Proposal<'a> {
    /// The folder of its clones, in the state of the client.
    pub kind: &'a str,
    /// Every branch of this kind starts with it: this is how a change that waits is recognised.
    pub prefix: &'a str,
    /// What follows the prefix in the name of the branch, before the time.
    pub name: &'a str,
    pub title: &'a str,
    pub body: &'a str,
}

/// Open the pull request. `edit` gives the new text of the definition from the current one; it is
/// run on the clone, which may be newer than what was read before. Refused while another change of
/// this kind waits.
pub fn propose(
    token: &Token,
    full: &str,
    proposal: &Proposal<'_>,
    edit: impl Fn(&str) -> Result<String, Failure>,
) -> Result<Pending, Failure> {
    if let Some(waiting) = pending(token, full, proposal.prefix)? {
        return Err(Failure {
            subject: Some(format!("#{}", waiting.number)),
            ..coded(
                "change_waiting",
                format!(
                    "such a change already waits for a review: merge or close {}",
                    waiting.url
                ),
            )
        });
    }
    let answer = github::get(token, &format!("/repos/{full}")).map_err(failed)?;
    let base = answer.body["default_branch"]
        .as_str()
        .filter(|_| answer.status == 200)
        .ok_or_else(|| failed(answer.why()))?;

    // Another name each time: a branch left by a closed pull request is never overwritten.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let branch = format!("{}{}-{now}", proposal.prefix, proposal.name);
    let folder = state_folder()?
        .join(proposal.kind)
        .join(full.replace('/', "--"));
    clean(&folder)?;
    let pushed = push(full, &folder, &branch, proposal.title, edit);
    let cleaned = clean(&folder);
    pushed?;
    cleaned?;
    let (number, title) =
        github::open_pull_request(token, full, &branch, base, proposal.title, proposal.body)
            .map_err(|why| {
                failed(format!(
                    "the branch {branch} is pushed, but its pull request cannot be opened: {why}"
                ))
            })?;
    Ok(request(full, number, title))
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
    edit: impl Fn(&str) -> Result<String, Failure>,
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
    .map_err(|why| failed(format!("cannot clone with your Git access: {why}")))?;
    write(folder, edit)?;
    let git = |args: &[&str]| tool("git", args, Some(folder));
    git(&["switch", "--quiet", "--create", branch])
        .and_then(|()| git(&["commit", "--quiet", "-m", message, "--", DEFINITION_PATH]))
        .map_err(|why| failed(format!("cannot commit: {why}")))?;
    git(&["push", "--quiet", "origin", "HEAD"]).map_err(|why| failed(format!("cannot push: {why}")))
}

/// Change the definition of the clone. A repository could hold a link there, which would have
/// another file of the workstation written: only a real file in a real folder is.
fn write(clone: &Path, edit: impl Fn(&str) -> Result<String, Failure>) -> Result<(), Failure> {
    let cannot = |e: std::io::Error| failed(format!("cannot change {DEFINITION_PATH}: {e}"));
    let file = clone.join(DEFINITION_PATH);
    let folder = file.parent().unwrap_or(clone);
    let real = folder.symlink_metadata().map_err(cannot)?.is_dir()
        && file.symlink_metadata().map_err(cannot)?.is_file();
    if !real {
        return Err(failed(format!("{DEFINITION_PATH} is not a regular file")));
    }
    let text = std::fs::read_to_string(&file).map_err(cannot)?;
    std::fs::write(&file, edit(&text)?).map_err(cannot)
}

/// Why a definition, or what it would become, is not valid.
pub fn refused(problems: &[Problem]) -> Failure {
    let said: Vec<_> = problems
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .take(MAX_LISTED)
        .map(|p| plain(&format!("{}: {} {}", p.pointer, p.message, p.hint)))
        .collect();
    failed(format!("{DEFINITION_PATH} is refused: {}", said.join("; ")))
}

/// The definition of the default branch.
pub fn definition(token: &Token, full: &str) -> Result<String, Failure> {
    definition_at(token, full, "")
}

/// The definition a pull request would bring.
pub fn proposed(token: &Token, full: &str, number: u64) -> Result<String, Failure> {
    definition_at(token, full, &format!("?ref=refs/pull/{number}/head"))
}

fn definition_at(token: &Token, full: &str, query: &str) -> Result<String, Failure> {
    let path = format!("/repos/{full}/contents/{DEFINITION_PATH}{query}");
    let answer = github::get(token, &path).map_err(failed)?;
    if answer.status == 404 {
        return Err(failed(format!(
            "the default branch of {full} has no {DEFINITION_PATH}, or the app has no access to it"
        )));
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

/// The open pull request whose branch starts with `prefix`. One from a fork is somebody else's.
pub fn pending(token: &Token, full: &str, prefix: &str) -> Result<Option<Pending>, Failure> {
    let path = format!("/repos/{full}/pulls?state=open&per_page=100");
    let answer = github::get(token, &path).map_err(failed)?;
    let list = answer
        .body
        .as_array()
        .filter(|_| answer.status == 200)
        .ok_or_else(|| failed(answer.why()))?;
    Ok(list.iter().find_map(|pull| waiting(full, prefix, pull)))
}

fn waiting(full: &str, prefix: &str, pull: &Value) -> Option<Pending> {
    let head = &pull["head"];
    let ours = head["ref"].as_str()?.starts_with(prefix)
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

    #[test]
    fn base64_is_read_on_several_lines() {
        assert_eq!(decode("aMOp\nIQ==\n").unwrap(), "hé!".as_bytes());
        assert_eq!(decode("++//").unwrap(), [0xfb, 0xef, 0xff]);
        assert!(decode("a-b_").is_none());
    }

    #[test]
    fn a_change_that_waits_is_one_of_this_repository() {
        let pull = |branch: &str, repo: &str| {
            json!({"number": 7, "title": "t\u{1b}[31m",
                "head": {"ref": branch, "repo": {"full_name": repo}}})
        };
        let found = waiting(
            "acme/demo",
            "spillway/agents-",
            &pull("spillway/agents-shared-1", "Acme/demo"),
        )
        .unwrap();
        assert_eq!(found.url, "https://github.com/acme/demo/pull/7");
        assert!(!found.title.contains('\u{1b}'));
        for other in [
            pull("spillway/agents-shared-1", "eve/demo"),
            pull("feature", "acme/demo"),
            json!({"head": {"ref": "spillway/agents-shared-1", "repo": null}}),
        ] {
            assert_eq!(waiting("acme/demo", "spillway/agents-", &other), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_written_through() {
        let clone = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("project.toml");
        std::fs::write(&victim, "kept").unwrap();
        let folder = clone.path().join(".spillway");
        std::os::unix::fs::symlink(outside.path(), &folder).unwrap();
        assert!(write(clone.path(), |_| Ok("changed".into())).is_err());
        std::fs::remove_file(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&victim, folder.join("project.toml")).unwrap();
        assert!(write(clone.path(), |_| Ok("changed".into())).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "kept");
    }
}
