//! `spillway task`: publish the reviewed work of a task from this workstation, which alone
//! pushes, report what became of its pull request, link it to a card and close it.
//!
//! The branch comes from a machine where agents work. It is fetched into the operator's clone and
//! pushed by its commit id, never checked out: the hooks that run are those of the operator's
//! checkout.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitCode};

use serde_json::{json, Map, Value};
use spillway_common::repository::{Repository, RepositoryList};
use spillway_routing::plain;

use crate::client::{self, Environment};
use crate::env::{actor, failed, find, finish, of, operator_only, usage, Failure, Line};

use crate::moving::{self, Stopped};
use crate::orchestrator::Options;
use crate::{environments, github, project, transport};

const HELP: &str = "\
spillway task: the orchestrator's tasks

Usage: spillway task <command> <task-id> [--orchestrator <env>]

Commands:
  link <task-id> --card <id> --title <title> --list <list>
              record the card of the task, as it is on the board
  publish <task-id> --clone <path>
              fetch the reviewed commit, push it (the clone's pre-push hook runs), open the
              pull request and tell the orchestrator
  sync <task-id>
              tell the orchestrator whether the pull request was merged or closed
  done <task-id>
              close as done a task whose pull request was closed without merge
  move <project> --from <env> --to <env>
              move a project and its tasks to another orchestrator

--orchestrator: the environment the orchestrator runs on (default: local).
--clone: your own clone of the repository, whose origin is on GitHub.
";

const CARD_OPTIONS: [&str; 3] = ["--card", "--title", "--list"];

pub fn task(args: impl Iterator<Item = OsString>) -> ExitCode {
    let (card, rest) = Options::take(args, &CARD_OPTIONS);
    finish(rest.into_iter(), HELP, |line| run(line, &card?))
}

fn run(line: &Line, card: &Options) -> Result<String, Failure> {
    let [command, id] = line.words.as_slice() else {
        return Err(usage("expected a command and a task id (see --help)"));
    };
    operator_only(&actor())?;
    card.allow(if command == "link" {
        &CARD_OPTIONS
    } else {
        &[]
    })?;
    match command.as_str() {
        "link" => {
            line.allow(&["--orchestrator"], &[])?;
            link(&orchestrator(line)?, id, card)
        }
        "done" => {
            line.allow(&["--orchestrator"], &[])?;
            done(&orchestrator(line)?, id)
        }
        "publish" => {
            line.allow(&["--clone", "--orchestrator"], &[])?;
            let clone = line
                .value("--clone")
                .ok_or_else(|| usage("publish needs --clone <path>"))?;
            publish(&orchestrator(line)?, id, Path::new(clone))
        }
        "sync" => {
            line.allow(&["--orchestrator"], &[])?;
            sync(&orchestrator(line)?, id)
        }
        "move" => {
            line.allow(&["--from", "--to"], &[])?;
            let option = |name| {
                line.value(name)
                    .ok_or_else(|| usage(format!("move needs {name} <env>")))
            };
            move_project(&find(option("--from")?)?, &find(option("--to")?)?, id)
        }
        other => Err(usage(format!("unknown command '{}'", plain(other)))),
    }
}

fn orchestrator(line: &Line) -> Result<Environment, Failure> {
    find(line.value("--orchestrator").unwrap_or(environments::LOCAL))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn call(on: &Environment, command: &str, args: Value) -> Result<Value, Failure> {
    on.orchestrator(command, object(args), &actor())
        .map_err(|p| of(&on.name, &p))
}

fn show(on: &Environment, id: &str) -> Result<Value, Failure> {
    Ok(call(on, "task.show", json!({ "task": id }))?["task"].take())
}

fn text<'a>(task: &'a Value, name: &str) -> Result<&'a str, Failure> {
    task[name]
        .as_str()
        .ok_or_else(|| failed(format!("the task has no {name}")))
}

/// The environment of the task, and its repository there.
fn place(task: &Value) -> Result<(Environment, Repository), Failure> {
    let on = find(text(task, "environment")?)?;
    let project = text(task, "project")?;
    let list = on
        .read("repo.list", Map::new(), &actor())
        .and_then(client::typed::<RepositoryList>)
        .map_err(|p| of(&on.name, &p))?;
    let repository = list
        .repositories
        .into_iter()
        .find(|r| r.project.rsplit('/').next() == Some(project))
        .ok_or_else(|| failed("the environment no longer holds the repository of the task"))?;
    Ok((on, repository))
}

fn plain_word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(['-', '.'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `owner/name` of a `github/owner/name` remote.
fn slug(repository: &Repository) -> Result<&str, Failure> {
    repository
        .remote
        .strip_prefix("github/")
        .filter(|s| {
            s.split_once('/')
                .is_some_and(|(o, n)| plain_word(o) && plain_word(n))
        })
        .ok_or_else(|| failed("only a repository on GitHub can be published"))
}

fn git(clone: &Path, ssh: Option<&str>, args: &[&str]) -> Result<String, Failure> {
    let mut command = Command::new("git");
    command.arg("-C").arg(clone).args(args);
    if let Some(ssh) = ssh {
        command.env("GIT_SSH_COMMAND", ssh);
    }
    let output = command
        .output()
        .map_err(|e| failed(format!("cannot run git: {e}")))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<String> = said.lines().rev().take(5).map(plain).collect();
        let said: Vec<String> = lines.into_iter().rev().collect();
        return Err(failed(format!("git {}: {}", args[0], said.join("\n"))));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The clone must push where the task's repository is.
fn check_clone(clone: &Path, slug: &str) -> Result<(), Failure> {
    let url = git(clone, None, &["remote", "get-url", "--push", "origin"])?;
    let url = url.trim_end_matches('/').trim_end_matches(".git");
    let expected = [
        format!("git@github.com:{slug}"),
        format!("ssh://git@github.com/{slug}"),
        format!("https://github.com/{slug}"),
    ];
    if expected.iter().any(|e| e.eq_ignore_ascii_case(url)) {
        Ok(())
    } else {
        Err(failed(format!(
            "the origin of this clone is not github.com/{slug}"
        )))
    }
}

fn publish(orchestrator: &Environment, id: &str, clone: &Path) -> Result<String, Failure> {
    let task = show(orchestrator, id)?;
    if task["state"] != "review" || task["waiting_reason"] != "publication" {
        return Err(failed("the task does not wait for publication"));
    }
    if let Some(number) = task["pull_request"]["number"].as_u64() {
        return Ok(format!("already published as pull request {number}\n"));
    }
    let branch = text(&task, "branch")?;
    // Only a branch the orchestrator made: never one that matters.
    if !branch.strip_prefix("task/").is_some_and(plain_word) {
        return Err(failed("the branch of the task is not a task branch"));
    }
    let commit = text(&task, "accepted")?;
    if !(commit.len() >= 40 && commit.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(failed("the reviewed commit of the task is not a commit id"));
    }
    let (on, repository) = place(&task)?;
    let slug = slug(&repository)?;
    check_clone(clone, slug)?;

    let dir = &repository.dir;
    let safe_dir = dir.starts_with('/')
        && dir
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
    if !safe_dir {
        return Err(failed("the environment names an unexpected folder"));
    }
    let (url, ssh) = match &on.remote {
        None => (dir.clone(), None),
        Some(named) => {
            let folder = environments::folder().map_err(failed)?;
            let pin = transport::Pin {
                name: named.name.clone(),
                file: environments::key_file(&folder, &named.name),
                learn: false,
            };
            let ssh = transport::git_ssh(&pin).map_err(failed)?;
            (format!("{}:{dir}", named.address), Some(ssh))
        }
    };
    let reference = format!("refs/heads/{branch}");
    git(
        clone,
        ssh.as_deref(),
        &[
            "fetch",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            &url,
            &reference,
        ],
    )?;
    let fetched = git(clone, None, &["rev-parse", "FETCH_HEAD"])?;
    if fetched != commit {
        return Err(failed(
            "the branch moved since it was reviewed: nothing was pushed",
        ));
    }
    let spec = format!("{commit}:{reference}");
    git(
        clone,
        None,
        &["push", "--no-recurse-submodules", "origin", &spec],
    )?;

    let title = plain(text(&task, "title")?);
    let token = project::token()?;
    let (number, title) = github::open_pull_request(
        &token,
        slug,
        branch,
        repository.default_branch.as_deref().unwrap_or("main"),
        &title,
        &format!("Task {}.", plain(id)),
    )
    .map_err(failed)?;
    call(
        orchestrator,
        "task.publication",
        json!({"task": id, "number": number, "title": title}),
    )?;
    Ok(format!("pull request {number} of {slug}\n"))
}

fn link(orchestrator: &Environment, id: &str, card: &Options) -> Result<String, Failure> {
    let option = |name| {
        card.value(name)
            .ok_or_else(|| usage(format!("link needs {name}")))
    };
    let card = json!({
        "id": option("--card")?, "title": option("--title")?, "list": option("--list")?,
    });
    call(orchestrator, "task.link", json!({"task": id, "card": card}))?;
    Ok(format!("task {}: linked to the card\n", plain(id)))
}

/// The number of the task's pull request, and what GitHub says of it now.
fn pull_request(task: &Value) -> Result<(u64, String), Failure> {
    let number = task["pull_request"]["number"]
        .as_u64()
        .ok_or_else(|| failed("the task has no pull request"))?;
    let (_, repository) = place(task)?;
    let slug = slug(&repository)?;
    let token = project::token()?;
    let state = github::pull_request_state(&token, slug, number).map_err(failed)?;
    Ok((number, state.into()))
}

/// A pull request closed without merge says nothing of the work: only the operator does.
fn done(orchestrator: &Environment, id: &str) -> Result<String, Failure> {
    let task = show(orchestrator, id)?;
    if task["state"] == "done" {
        return Ok(format!("task {}: already done\n", plain(id)));
    }
    if task["state"] != "review" || task["pull_request"]["number"].as_u64().is_none() {
        return Err(failed(
            "only a task in review with a pull request can be closed as done",
        ));
    }
    let (number, state) = pull_request(&task)?;
    let report = match state.as_str() {
        "merged" => json!({"task": id, "state": state}),
        "closed" => json!({"task": id, "state": state, "done": true}),
        _ => {
            return Err(failed(format!(
                "pull request {number} is still open: merge or close it on GitHub first"
            )))
        }
    };
    call(orchestrator, "task.pull-request", report)?;
    Ok(format!(
        "task {}: done, pull request {number} {state}\n",
        plain(id)
    ))
}

fn sync(orchestrator: &Environment, id: &str) -> Result<String, Failure> {
    let task = show(orchestrator, id)?;
    let (number, state) = pull_request(&task)?;
    if state != "open" && task["state"] == "review" {
        call(
            orchestrator,
            "task.pull-request",
            json!({"task": id, "state": state}),
        )?;
    }
    Ok(format!("pull request {number}: {state}\n"))
}

fn move_project(from: &Environment, to: &Environment, project: &str) -> Result<String, Failure> {
    if from.name == to.name {
        return Err(usage("--from and --to are the same orchestrator"));
    }
    let on = |name: &str| if name == from.name { from } else { to };
    let asked = |name: &str, command: &str, args| call(on(name), command, args);
    match moving::project(asked, &from.name, &to.name, project) {
        Ok(moved) => {
            let mut text = format!("{project}: {} tasks moved to {}\n", moved.tasks, to.name);
            if !moved.rules.is_empty() {
                // The names come from the old orchestrator.
                let rules = spillway_log::view::escape(&moved.rules.join(", "));
                text += &format!("Its rules are off there, enable them again: {rules}\n");
            }
            Ok(text)
        }
        Err(Stopped::NotManaged) => {
            Err(failed("the old orchestrator does not manage this project"))
        }
        Err(Stopped::AlreadyManaged) => {
            Err(failed("the new orchestrator already manages this project"))
        }
        Err(Stopped::Local) => Err(failed(
            "the tasks of this project run on 'local', which is another machine for the new \
             orchestrator: nothing was moved",
        )),
        Err(Stopped::Before(failure)) => Err(failure),
        Err(Stopped::Undone {
            error: mut failure,
            back,
        }) => {
            failure.message = format!(
                "{}: the move failed, {}",
                failure.message,
                if back {
                    "the project stays where it was"
                } else {
                    "and the old orchestrator must be given the project again (project.assign)"
                }
            );
            Err(failure)
        }
        Err(Stopped::Unreleased(mut failure)) => {
            failure.message = format!(
                "{project} now runs on {}, but the old orchestrator kept it exported: {}",
                to.name, failure.message
            );
            Err(failure)
        }
    }
}
