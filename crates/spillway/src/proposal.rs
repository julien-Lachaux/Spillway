//! A change of the files of `.spillway/`, asked for by a pull request so that it is reviewed like
//! any other. The clone and the push use the operator's own Git access; the token only reads GitHub
//! and opens the request.

use std::fs::Metadata;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use spillway_project::definition::{Problem, Severity, DEFINITION_PATH, MAX_BYTES};
use spillway_routing::plain;

use crate::deploy::{private_folder, remote_git, state_folder, tool};
use crate::failure::{coded, failed, Failure};
use crate::github::{self, Token};
use crate::identity;

const MAX_LISTED: usize = 3;

/// A pull request opened by Spillway that is still open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pending {
    pub number: u64,
    pub title: String,
    pub url: String,
}

/// A pull request to open. Every text is Spillway's own: nothing read in a repository goes in them.
pub struct Change<'a> {
    /// The folder of its clones, in the state of the client.
    pub kind: &'a str,
    /// The start of the name of its branch: the time follows.
    pub branch: &'a str,
    /// Of the commit too.
    pub title: &'a str,
    pub body: &'a str,
    /// The files `edit` may write: nothing else is committed.
    pub paths: &'a [&'a str],
}

/// Make a change in a temporary clone, push it on a branch of its own and open its pull request.
pub fn propose(
    token: &Token,
    full: &str,
    change: &Change<'_>,
    edit: impl FnOnce(&Path) -> Result<(), Failure>,
) -> Result<Pending, Failure> {
    let answer = github::get(token, &format!("/repos/{full}")).map_err(failed)?;
    let base = answer.body["default_branch"]
        .as_str()
        .filter(|_| answer.status == 200)
        .ok_or_else(|| failed(answer.why()))?;

    // Another name each time: a branch left by a closed pull request is never overwritten.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let branch = format!("{}-{now}", change.branch);
    let folder = state_folder()?
        .join(change.kind)
        .join(full.replace('/', "--"));
    clean(&folder)?;
    let pushed = push(full, &folder, &branch, change, edit);
    let cleaned = clean(&folder);
    pushed?;
    cleaned?;
    let (number, title) =
        github::open_pull_request(token, full, &branch, base, change.title, change.body).map_err(
            |why| {
                coded(
            "pull_request_failed",
            format!("the branch {branch} is pushed, but its pull request cannot be opened: {why}"),
        )
            },
        )?;
    Ok(request(full, number, title))
}

fn clean(folder: &Path) -> Result<(), Failure> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(failed(format!("cannot clean up: {e}"))),
        _ => Ok(()),
    }
}

/// The change, on a new branch made in a temporary clone.
fn push(
    full: &str,
    folder: &Path,
    branch: &str,
    change: &Change<'_>,
    edit: impl FnOnce(&Path) -> Result<(), Failure>,
) -> Result<(), Failure> {
    if let Some(parent) = folder.parent() {
        private_folder(parent).map_err(|e| failed(e.to_string()))?;
    }
    let target = folder
        .to_str()
        .ok_or_else(|| failed("the state folder has an unusual name"))?;
    let url = format!("git@github.com:{full}.git");
    remote_git(
        &["clone", "--quiet", "--depth", "1", "--", &url, target],
        None,
        |why| {
            coded(
                "git_failed",
                format!("cannot clone with your Git access: {why}"),
            )
        },
    )?;
    // A file the change deletes is committed too.
    let before: Vec<_> = present(folder, change.paths).collect();
    edit(folder)?;
    let mut touched = before.clone();
    touched.extend(present(folder, change.paths).filter(|p| !before.contains(p)));
    commit(folder, branch, change, &touched)?;
    remote_git(
        &["push", "--quiet", "origin", "HEAD"],
        Some(folder),
        |why| coded("git_failed", format!("cannot push: {why}")),
    )
}

fn present<'a>(folder: &'a Path, paths: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
    paths.iter().copied().filter(|p| folder.join(p).is_file())
}

/// The files of the change, committed on `branch`. It stays on this workstation: a failure here
/// is not one of reaching GitHub.
fn commit(folder: &Path, branch: &str, change: &Change<'_>, paths: &[&str]) -> Result<(), Failure> {
    let git = |args: &[&str]| tool("git", args, Some(folder));
    let mut add = vec!["add", "--"];
    add.extend(paths);
    let signed = identity::options(folder)?;
    git(&["switch", "--quiet", "--create", branch])
        .and_then(|()| git(&add))
        .and_then(|()| {
            git(&identity::with(
                &signed,
                &["commit", "--quiet", "-m", change.title],
            ))
        })
        .map_err(|why| coded("git_commit_failed", format!("cannot commit: {why}")))
}

/// The place of a file of `.spillway/` in a clone, and whether it is there. A repository could
/// hold a link, which would have another file of the workstation read or written: only a real
/// file in a real folder is.
fn place(clone: &Path, path: &str) -> Result<(PathBuf, bool), Failure> {
    let file = clone.join(path);
    let real = |place: &Path, is: fn(&Metadata) -> bool| match place.symlink_metadata() {
        Ok(found) if is(&found) => Ok(true),
        Ok(_) => Err(failed(format!("{path} is not a regular file"))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(failed(format!("cannot read {path}: {e}"))),
    };
    let mut folder = clone.to_path_buf();
    for part in Path::new(path).parent().into_iter().flatten() {
        folder.push(part);
        if !real(&folder, Metadata::is_dir)? {
            return Ok((file, false));
        }
    }
    let there = real(&file, Metadata::is_file)?;
    Ok((file, there))
}

/// A file of `.spillway/` in a clone, if it is there.
pub fn read_file(clone: &Path, path: &str) -> Result<Option<String>, Failure> {
    let (file, there) = place(clone, path)?;
    if !there {
        return Ok(None);
    }
    std::fs::read_to_string(file)
        .map(Some)
        .map_err(|e| failed(format!("cannot read {path}: {e}")))
}

pub fn write_file(clone: &Path, path: &str, text: &str) -> Result<(), Failure> {
    let (file, _) = place(clone, path)?;
    std::fs::create_dir_all(file.parent().unwrap_or(clone))
        .and_then(|()| std::fs::write(&file, text))
        .map_err(|e| failed(format!("cannot change {path}: {e}")))
}

pub fn delete_file(clone: &Path, path: &str) -> Result<(), Failure> {
    let (file, there) = place(clone, path)?;
    if !there {
        return Ok(());
    }
    std::fs::remove_file(file).map_err(|e| failed(format!("cannot delete {path}: {e}")))
}

/// Change the definition of a clone, which may be newer than what was read before.
pub fn edit_definition(
    clone: &Path,
    edit: impl FnOnce(&str) -> Result<String, Failure>,
) -> Result<(), Failure> {
    let text = read_file(clone, DEFINITION_PATH)?
        .ok_or_else(|| failed(format!("{DEFINITION_PATH} is not a regular file")))?;
    write_file(clone, DEFINITION_PATH, &edit(&text)?)
}

pub fn refused(problems: &[Problem]) -> Failure {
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

/// The definition of the default branch, that must have one.
pub fn definition(token: &Token, full: &str) -> Result<String, Failure> {
    found(token, full)?.ok_or_else(|| {
        coded(
            "definition_missing",
            format!(
                "the default branch of {full} has no {DEFINITION_PATH}, or the app has no access to it"
            ),
        )
    })
}

/// The definition of the default branch, if it has one.
pub fn found(token: &Token, full: &str) -> Result<Option<String>, Failure> {
    found_at(token, full, "")
}

/// The definition of this branch; `None` when the branch or the file is not there. A name that
/// does not go as it is in an address is taken for a branch that is not there.
pub fn on_branch(token: &Token, full: &str, branch: &str) -> Result<Option<String>, Failure> {
    let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/');
    if branch.is_empty() || !branch.bytes().all(safe) {
        return Ok(None);
    }
    found_at(token, full, &format!("?ref=refs/heads/{branch}"))
}

/// The definition a pull request would bring.
pub fn proposed(token: &Token, full: &str, number: u64) -> Result<Option<String>, Failure> {
    found_at(token, full, &format!("?ref=refs/pull/{number}/head"))
}

fn found_at(token: &Token, full: &str, query: &str) -> Result<Option<String>, Failure> {
    text_at(token, full, DEFINITION_PATH, query, MAX_BYTES)
}

/// A text file of the default branch, if it is there. `file` goes in an address as it is.
pub fn text_of(
    token: &Token,
    full: &str,
    file: &str,
    max: usize,
) -> Result<Option<String>, Failure> {
    text_at(token, full, file, "", max)
}

fn text_at(
    token: &Token,
    full: &str,
    file: &str,
    query: &str,
    max: usize,
) -> Result<Option<String>, Failure> {
    let path = format!("/repos/{full}/contents/{file}{query}");
    let answer = github::get(token, &path).map_err(failed)?;
    if answer.status == 404 {
        return Ok(None);
    }
    if answer.status != 200 {
        return Err(failed(answer.why()));
    }
    // A link is answered with another type, a folder with a list.
    Some(&answer.body)
        .filter(|body| body["type"] == "file" && body["encoding"] == "base64")
        .and_then(|body| decode(body["content"].as_str()?))
        .filter(|bytes| bytes.len() <= max)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(Some)
        .ok_or_else(|| failed(format!("{file} is not a readable text file")))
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

/// The open pull request whose branch starts with `branch`. One from a fork is somebody else's.
pub fn pending(token: &Token, full: &str, branch: &str) -> Result<Option<Pending>, Failure> {
    let list = open_pulls(token, full)?;
    Ok(first(full, &list, branch))
}

/// Among those of [`open_pulls`], the one whose branch starts with `branch`.
pub fn first(full: &str, list: &[Value], branch: &str) -> Option<Pending> {
    list.iter().find_map(|pull| waiting(full, pull, branch))
}

pub fn open_pulls(token: &Token, full: &str) -> Result<Vec<Value>, Failure> {
    let path = format!("/repos/{full}/pulls?state=open&per_page=100");
    let answer = github::get(token, &path).map_err(failed)?;
    answer
        .body
        .as_array()
        .filter(|_| answer.status == 200)
        .cloned()
        .ok_or_else(|| failed(answer.why()))
}

/// Refuse to go on while a change of this kind waits for its review.
pub fn none_pending(token: &Token, full: &str, branch: &str) -> Result<(), Failure> {
    let Some(waiting) = pending(token, full, branch)? else {
        return Ok(());
    };
    Err(Failure {
        subject: Some(format!("#{}", waiting.number)),
        ..coded(
            "change_pending",
            format!(
                "such a change already waits for a review: merge or close {}",
                waiting.url
            ),
        )
    })
}

fn waiting(full: &str, pull: &Value, branch: &str) -> Option<Pending> {
    let head = &pull["head"];
    let ours = head["ref"].as_str()?.starts_with(branch)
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

    const BRANCH: &str = "spillway/agents-";

    #[test]
    fn base64_is_read_on_several_lines() {
        assert_eq!(decode("aMOp\nIQ==\n").unwrap(), "hé!".as_bytes());
        assert_eq!(decode("++//").unwrap(), [0xfb, 0xef, 0xff]);
        assert!(decode("a-b_").is_none());
    }

    #[test]
    fn a_commit_that_fails_is_not_a_failure_to_reach_github() {
        let clone = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| tool("git", args, Some(clone.path())).unwrap();
        git(&["init", "--quiet"]);
        git(&["config", "user.name", "t"]);
        git(&["config", "user.email", "t@example.com"]);
        let change = Change {
            kind: "test",
            branch: BRANCH,
            title: "chore: test",
            body: "",
            paths: &[DEFINITION_PATH],
        };
        // Nothing to commit.
        let refused =
            commit(clone.path(), "spillway/agents-test", &change, change.paths).unwrap_err();
        assert_eq!(refused.code, "git_commit_failed");
    }

    #[test]
    fn a_change_that_waits_is_one_of_this_repository() {
        let pull = |branch: &str, repo: &str| {
            json!({"number": 7, "title": "t\u{1b}[31m",
                "head": {"ref": branch, "repo": {"full_name": repo}}})
        };
        let found = waiting(
            "acme/demo",
            &pull("spillway/agents-shared-1", "Acme/demo"),
            BRANCH,
        )
        .unwrap();
        assert_eq!(found.url, "https://github.com/acme/demo/pull/7");
        assert!(!found.title.contains('\u{1b}'));
        for other in [
            pull("spillway/agents-shared-1", "eve/demo"),
            pull("feature", "acme/demo"),
            json!({"head": {"ref": "spillway/agents-shared-1", "repo": null}}),
        ] {
            assert_eq!(waiting("acme/demo", &other, BRANCH), None);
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
        assert!(edit_definition(clone.path(), |_| Ok("changed".into())).is_err());
        std::fs::remove_file(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&victim, folder.join("project.toml")).unwrap();
        assert!(edit_definition(clone.path(), |_| Ok("changed".into())).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "kept");
    }
}
