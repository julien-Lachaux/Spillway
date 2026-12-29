//! Which agents a project has, and what it adds to their instructions: read from its default
//! branch on GitHub, and changed by a pull request ([`crate::proposal`]). The definition Spillway
//! provides for an agent is only read.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;
use spillway_common::text::is_hidden;
use spillway_project::catalog::{self, Item, Kind};
use spillway_project::definition::{
    agent_settings, set_active_agents, suspicious_lines, DEFINITION_PATH,
};

use crate::deploy::{full_name, token};
use crate::failure::{coded, failed, usage, Failure};
use crate::github::{self, Token};
use crate::proposal::{
    definition, delete_file, edit_definition, first, none_pending, open_pulls, propose, refused,
    text_of, write_file, Change, Pending,
};

/// Every branch made here starts with one of these: this is how a change that waits is recognised.
const CHOICE_BRANCH: &str = "spillway/active-agents-";
const TEXT_BRANCH: &str = "spillway/agent-text-";
/// The only folder where an overlay is changed: a declared path could name any file of the project.
const OVERLAYS: &str = ".spillway/overlays";
/// Where the definitions are, and where they were: a project moves them by its next `upgrade`.
const DEFINITIONS: &str = ".spillway/agents";
const FORMER_DEFINITIONS: &str = ".claude/agents";
/// As `spillway-project check`.
const MAX_OVERLAY_BYTES: usize = 32 * 1024;
const MAX_DEFINITION_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Agent {
    pub key: &'static str,
    pub active: bool,
    /// What Spillway deduces when the project says nothing, and why.
    pub automatic: bool,
    pub why: &'static str,
    /// The project has instructions of its own for it.
    pub customised: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Agents {
    pub agents: Vec<Agent>,
    /// The definitions of this project are still where an earlier Spillway put them.
    pub former: bool,
    /// The change of the active agents that waits for a review.
    pub pending: Option<Pending>,
    /// Those of the instructions, by agent.
    pub pending_texts: BTreeMap<&'static str, Pending>,
}

/// The two texts of an agent, and where they are in the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Texts {
    /// `None`: the default branch does not have it.
    pub provided: Option<String>,
    pub provided_path: String,
    /// `None`: the project adds nothing.
    pub project: Option<String>,
    pub project_path: String,
    /// The project keeps it where it is not changed from here.
    pub elsewhere: bool,
}

pub fn read(full: &str) -> Result<Agents, Failure> {
    let full = full_name(full)?;
    let token = token()?;
    let tree = parsed(&definition(&token, full)?)?;
    let there = files_of(&token, full, OVERLAYS)?;
    let former = files_of(&token, full, DEFINITIONS)?.is_empty()
        && files_of(&token, full, FORMER_DEFINITIONS)?
            .iter()
            .any(|path| keys().any(|key| *path == catalog::former_definition_path(key)));
    let pulls = open_pulls(&token, full)?;
    let pending_texts = keys()
        .filter_map(|key| Some((key, first(full, &pulls, &text_branch(key))?)))
        .collect();
    Ok(Agents {
        agents: agents(&tree, &there),
        former,
        pending: first(full, &pulls, CHOICE_BRANCH),
        pending_texts,
    })
}

/// Ask for these agents, active or not, by a pull request. `None`: nothing to change.
pub fn choose(full: &str, wanted: &BTreeMap<String, bool>) -> Result<Option<Pending>, Failure> {
    let full = full_name(full)?;
    if let Some(unknown) = wanted.keys().find(|key| known(key).is_none()) {
        return Err(no_such(unknown));
    }
    let edited = |text: &str| set_active_agents(text, wanted).map_err(|p| refused(&p));
    let token = token()?;
    // Before any clone: a definition that is not valid is refused here.
    let text = definition(&token, full)?;
    if edited(&text)? == text {
        return Ok(None);
    }
    none_pending(&token, full, CHOICE_BRANCH)?;
    let body = format!(
        "{}Changes `agents.<name>.enabled` in `{DEFINITION_PATH}`. A task given to an agent that is \
         off fails, and a rule that starts one does not run.\n\nOpened by Spillway.",
        said(&agents(&parsed(&text)?, &BTreeSet::new()), wanted)
    );
    let change = Change {
        kind: "agents",
        branch: CHOICE_BRANCH.trim_end_matches('-'),
        title: "chore: choose the active agents",
        body: &body,
        paths: &[DEFINITION_PATH],
    };
    propose(&token, full, &change, |clone| {
        edit_definition(clone, edited)
    })
    .map(Some)
}

/// What the reader of the pull request must see first.
fn said(before: &[Agent], wanted: &BTreeMap<String, bool>) -> String {
    let turned = |active: bool| -> Vec<String> {
        before
            .iter()
            .filter(|a| a.active != active && wanted.get(a.key) == Some(&active))
            .map(|a| format!("`{}`", a.key))
            .collect()
    };
    let line = |word: &str, keys: Vec<String>| match keys.is_empty() {
        true => String::new(),
        false => format!("{word}: {}.\n\n", keys.join(", ")),
    };
    line("Turned off", turned(false)) + &line("Turned on", turned(true))
}

pub fn texts(full: &str, agent: &str) -> Result<Texts, Failure> {
    let full = full_name(full)?;
    let key = known(agent).ok_or_else(|| no_such(agent))?;
    let token = token()?;
    let tree = parsed(&definition(&token, full)?)?;
    let project_path = overlay_path(&tree, key);
    let mut provided_path = catalog::definition_path(key);
    let mut provided = text_of(&token, full, &provided_path, MAX_DEFINITION_BYTES)?;
    if provided.is_none() {
        let former = catalog::former_definition_path(key);
        provided = text_of(&token, full, &former, MAX_DEFINITION_BYTES)?;
        if provided.is_some() {
            provided_path = former;
        }
    }
    let elsewhere = !editable(&project_path);
    Ok(Texts {
        provided,
        project: match elsewhere {
            true => None,
            false => text_of(&token, full, &project_path, MAX_OVERLAY_BYTES)?,
        },
        provided_path,
        project_path,
        elsewhere,
    })
}

/// Ask for these instructions by a pull request; `None` or a blank text deletes them. `read` is
/// what they were written from: refused when the default branch has something else by now. The
/// answer is `None` when it already says so.
pub fn write(
    full: &str,
    agent: &str,
    read: Option<&str>,
    content: Option<&str>,
) -> Result<Option<Pending>, Failure> {
    let full = full_name(full)?;
    let key = known(agent).ok_or_else(|| no_such(agent))?;
    let said = |text: Option<&str>| text.map(tidy).filter(|text| !text.is_empty());
    let content = said(content);
    if let Some(text) = &content {
        accepted(text)?;
    }
    let token = token()?;
    let path = overlay_path(&parsed(&definition(&token, full)?)?, key);
    if !editable(&path) {
        return Err(coded(
            "overlay_elsewhere",
            format!("the project keeps the overlay of {key} in {path}: change it there"),
        ));
    }
    let now = said(text_of(&token, full, &path, MAX_OVERLAY_BYTES)?.as_deref());
    if now == content {
        return Ok(None);
    }
    if now != said(read) {
        return Err(coded(
            "overlay_changed",
            format!("the instructions of {key} have changed since they were read"),
        ));
    }
    let branch = text_branch(key);
    none_pending(&token, full, &branch)?;
    let (title, what) = match content {
        Some(_) => (
            format!("chore: change the instructions of {key}"),
            "Changes what the project adds to the instructions of this agent",
        ),
        None => (
            format!("chore: remove the instructions of {key}"),
            "Removes what the project added to the instructions of this agent",
        ),
    };
    let body = format!(
        "{what}, in `{path}`. The definition Spillway provides does not change.\n\n\
         These are instructions a model follows: review them like code.\n\nOpened by Spillway."
    );
    let change = Change {
        kind: "agent-text",
        branch: branch.trim_end_matches('-'),
        title: &title,
        body: &body,
        paths: &[&path],
    };
    propose(&token, full, &change, |clone| match &content {
        Some(text) => write_file(clone, &path, text),
        None => delete_file(clone, &path),
    })
    .map(Some)
}

fn keys() -> impl Iterator<Item = &'static str> {
    catalog::deduce(&Value::Null)
        .into_iter()
        .filter(|item| item.kind == Kind::Agent)
        .map(|item| item.key)
}

fn known(agent: &str) -> Option<&'static str> {
    keys().find(|key| *key == agent)
}

fn no_such(agent: &str) -> Failure {
    usage(format!(
        "{} is not an agent of Spillway",
        spillway_routing::plain(agent)
    ))
}

fn text_branch(key: &str) -> String {
    format!("{TEXT_BRANCH}{key}-")
}

fn parsed(text: &str) -> Result<Value, Failure> {
    agent_settings(text).map_err(|problems| refused(&problems))?;
    toml::from_str(text).map_err(|_| failed("the definition is invalid"))
}

fn overlay_path(tree: &Value, key: &str) -> String {
    tree["agents"][key]["overlay"]
        .as_str()
        .map_or_else(|| catalog::default_overlay(key), str::to_string)
}

/// A name that goes as it is in an address, directly in the folder of the overlays.
fn editable(path: &str) -> bool {
    path.strip_prefix(OVERLAYS)
        .and_then(|rest| rest.strip_prefix('/')?.strip_suffix(".md"))
        .is_some_and(|name| {
            !name.is_empty()
                && !name.starts_with('.')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
}

/// The files of a folder of the default branch.
fn files_of(token: &Token, full: &str, folder: &str) -> Result<BTreeSet<String>, Failure> {
    let answer = github::get(token, &format!("/repos/{full}/contents/{folder}")).map_err(failed)?;
    match (answer.status, answer.body.as_array()) {
        (404, _) => Ok(BTreeSet::new()),
        (200, Some(list)) => Ok(list
            .iter()
            .filter(|entry| entry["type"] == "file")
            .filter_map(|entry| Some(format!("{folder}/{}", entry["name"].as_str()?)))
            .collect()),
        (200, None) => Err(failed(format!("{folder} is not a folder"))),
        _ => Err(failed(answer.why())),
    }
}

fn agents(tree: &Value, there: &BTreeSet<String>) -> Vec<Agent> {
    let of_agents = |items: Vec<Item>| items.into_iter().filter(|i| i.kind == Kind::Agent);
    of_agents(catalog::deduce(tree))
        .zip(of_agents(catalog::deduce_without_overrides(tree)))
        .map(|(now, own)| {
            let path = overlay_path(tree, now.key);
            Agent {
                key: now.key,
                active: now.active,
                automatic: own.active,
                why: own.reason,
                // One kept elsewhere was declared on purpose, and `check` says when it is missing.
                customised: there.contains(&path) || !editable(&path),
            }
        })
        .collect()
}

/// As it is written: lines of Unix, and one end of line at the end.
fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    match text.trim_end() {
        "" => String::new(),
        text => format!("{text}\n"),
    }
}

/// What must never reach a repository, or would not be seen by who reviews it.
fn accepted(text: &str) -> Result<(), Failure> {
    if text.len() > MAX_OVERLAY_BYTES {
        return Err(coded(
            "overlay_too_large",
            format!("the instructions are larger than {MAX_OVERLAY_BYTES} bytes"),
        ));
    }
    let on_line = |code: &str, line: usize, why: &str| Failure {
        subject: Some(line.to_string()),
        ..coded(code, format!("line {line} {why}"))
    };
    let unseen = |c: char| is_hidden(c) || (c.is_control() && c != '\t');
    if let Some(at) = text.lines().position(|line| line.contains(unseen)) {
        return Err(on_line(
            "overlay_hidden",
            at + 1,
            "has a character that cannot be seen",
        ));
    }
    match suspicious_lines(text).first() {
        Some(line) => Err(on_line(
            "overlay_secret",
            *line as usize,
            "looks like a secret",
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
        [agents.fixer]\nenabled = false\noverlay = \"docs/fixer.md\"\n";

    #[test]
    fn an_agent_says_what_spillway_would_have_chosen_and_whether_it_is_customised() {
        let there = BTreeSet::from([".spillway/overlays/dev-back.md".to_string()]);
        let all = agents(&parsed(TEXT).unwrap(), &there);
        assert_eq!(all.len(), 12);
        let of = |key: &str| all.iter().find(|a| a.key == key).unwrap();
        let fixer = of("fixer");
        assert_eq!(
            (fixer.active, fixer.automatic, fixer.why),
            (false, true, "always")
        );
        assert!(fixer.customised && of("dev-back").customised);
        assert!(!of("dev-front").customised);
    }

    #[test]
    fn only_a_plain_file_of_the_overlays_is_changed_from_here() {
        for key in keys() {
            assert!(editable(&catalog::default_overlay(key)), "{key}");
        }
        for path in [
            "docs/fixer.md",
            ".spillway/project.toml",
            ".spillway/overlays/../project.md",
            ".spillway/overlays/a/b.md",
            ".spillway/overlays/.md",
            ".spillway/overlays/a?ref=x.md",
            ".spillway/overlaysx/a.md",
            ".spillway/hooks/pre-push",
        ] {
            assert!(!editable(path), "{path}");
        }
    }

    #[test]
    fn a_text_that_cannot_be_reviewed_or_published_is_refused() {
        let code = |text: &str| accepted(&tidy(text)).err().map(|e| (e.code, e.subject));
        assert_eq!(code("- One rule.\r\n\t- Another, é.\r\n\r\n"), None);
        let of = |code: &str, line: &str| Some((code.to_string(), Some(line.to_string())));
        assert_eq!(code("fine\nhid\u{200b}den"), of("overlay_hidden", "2"));
        assert_eq!(code("\u{1b}[2J"), of("overlay_hidden", "1"));
        let secret = format!("a\nb\nAPI_TOKEN={}", "x1".repeat(8));
        assert_eq!(code(&secret), of("overlay_secret", "3"));
        let long = "word ".repeat(MAX_OVERLAY_BYTES / 5 + 1);
        assert_eq!(code(&long).unwrap().0, "overlay_too_large");
        assert_eq!(tidy(" \n\n"), "");
        assert_eq!(tidy("a\r\nb\n\n"), "a\nb\n");
    }
}
