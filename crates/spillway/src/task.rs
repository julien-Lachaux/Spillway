//! `spillway task`: publish the reviewed work of a task from this workstation, which alone
//! pushes, report what became of its pull request, link it to a card and close it.

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{json, Map, Value};
use spillway_routing::plain;

use crate::client::Environment;
use crate::env::{actor, failed, find, finish, of, operator_only, usage, Failure, Line};

use crate::moving::{self, Stopped};
use crate::orchestrator::Options;
use crate::publish::Published;
use crate::{environments, publish};

const HELP: &str = "\
spillway task: the orchestrator's tasks

Usage: spillway task <command> <task-id> [--orchestrator <env>]

Commands:
  link <task-id> --card <id> --title <title> --list <list>
              record the card of the task, as it is on the board
  publish <task-id> [--title <title>] [--clone <path>]
              fetch the reviewed commit, check it, push it, open the pull request and tell the
              orchestrator
  review <task-id>
              test and review again a task that waits for publication
  sync <task-id>
              tell the orchestrator whether the pull request was merged or closed
  done <task-id>
              close as done a task whose pull request was closed without merge
  move <project> --from <env> --to <env>
              move a project and its tasks to another orchestrator

--orchestrator: the environment the orchestrator runs on (default: local).
--title: the title of the pull request (default: the title of the task).
--clone: publish from your own clone of the repository, whose origin is on GitHub, so that its
pre-push hook runs. Without it, 'spillway-project check' reads the commit in a temporary
repository, removed afterwards.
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
    card.allow(match command.as_str() {
        "link" => &CARD_OPTIONS,
        "publish" => &["--title"],
        _ => &[],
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
            let choice = publish::Choice {
                title: card.value("--title"),
                clone: line.value("--clone").map(Path::new),
                commit: None,
                told: Some(&|warning| eprintln!("{warning}")),
            };
            publish(&orchestrator(line)?, id, &choice)
        }
        "review" => {
            line.allow(&["--orchestrator"], &[])?;
            call(&orchestrator(line)?, "task.review", json!({ "task": id }))?;
            Ok(format!("task {}: tested and reviewed again\n", plain(id)))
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

fn publish(
    orchestrator: &Environment,
    id: &str,
    choice: &publish::Choice<'_>,
) -> Result<String, Failure> {
    let done = publish::publish(orchestrator, id, choice, &actor(), &mut |_| {})?;
    Ok(match done {
        Published::Opened { repository, number } => {
            format!("pull request {number} of {repository}\n")
        }
        Published::Already { number } => format!("already published as pull request {number}\n"),
    })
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

fn done(orchestrator: &Environment, id: &str) -> Result<String, Failure> {
    let id_shown = plain(id);
    Ok(match publish::done(orchestrator, id, &actor())? {
        Some((number, state)) => format!("task {id_shown}: done, pull request {number} {state}\n"),
        None => format!("task {id_shown}: already done\n"),
    })
}

fn sync(orchestrator: &Environment, id: &str) -> Result<String, Failure> {
    let (number, state) = publish::sync(orchestrator, id, &actor())?;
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
