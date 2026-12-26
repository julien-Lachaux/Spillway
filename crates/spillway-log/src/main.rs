//! `spillway-log`: the journal of agent attempts. Each machine writes its own; the figures of the
//! model rotation are computed from it (`specs/spec-model-routing.md`).
//!
//! Exit codes: 0 done, 2 invalid input (nothing written), 1 internal error.

mod cli;

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use serde_json::json;

use cli::Args;
use spillway_log::event::{Approval, Event, Finish, Review, Start, Tokens, Unknown};
use spillway_log::fields;
use spillway_log::journal::{self, Content, Journal};
use spillway_log::stats::{self, Filter};
use spillway_log::view::{self, Attempt};
use spillway_routing::{default_path, load, Lane, LoadError, Matrix};

enum Failure {
    /// Nothing was written.
    Invalid(String),
    Internal(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Invalid(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Failure::Invalid(message.into())
    }
}

fn internal(e: impl std::fmt::Display) -> Failure {
    Failure::Internal(e.to_string())
}

/// A closed pipe (`| head`) is not an error.
fn out(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn warn(message: &str) {
    let _ = writeln!(std::io::stderr(), "spillway-log: {message}");
}

fn main() -> ExitCode {
    let words: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect();
    let result = match words {
        Ok(words) => run(&words),
        Err(_) => Err("the arguments must be UTF-8".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Invalid(message)) => {
            warn(&message);
            ExitCode::from(2)
        }
        Err(Failure::Internal(message)) => {
            warn(&view::escape(&message));
            ExitCode::FAILURE
        }
    }
}

fn run(words: &[String]) -> Result<(), Failure> {
    let Some((command, rest)) = words.split_first() else {
        out(cli::HELP);
        return Ok(());
    };
    if words.iter().any(|w| w == "-h" || w == "--help") {
        out(cli::HELP);
        return Ok(());
    }
    let command: fn(Args, &Path) -> Result<(), Failure> = match command.as_str() {
        "-V" | "--version" => {
            out(&format!(
                "{} {}\n",
                env!("CARGO_PKG_NAME"),
                spillway_common::version()
            ));
            return Ok(());
        }
        "start" => start,
        "finish" => finish,
        "review" => review,
        "approve" => approve,
        "show" => show,
        "chain" => chain,
        "stats" => figures,
        _ => return Err("unknown command (see spillway-log --help)".into()),
    };
    let args = Args::read(rest)?;
    command(args, &journal::default_path().map_err(internal)?)
}

/// The matrix of this machine; `None` when there is no file. A file that is there and cannot be
/// used refuses the command: ignoring it would drop the rules it carries.
fn matrix() -> Result<Option<Matrix>, Failure> {
    let Ok(path) = default_path(&|name| std::env::var_os(name)) else {
        return Ok(None);
    };
    if matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    load(&path).map(Some).map_err(|e| match e {
        LoadError::Io(message) => Failure::Internal(message),
        LoadError::Unusable(_) | LoadError::Invalid(_) => {
            "the matrix file is refused: run 'spillway routing check'".into()
        }
    })
}

fn declared(matrix: &Matrix, level: u32) -> Result<(), Failure> {
    let top = matrix.top_level();
    if level > top {
        return Err(format!("the matrix declares levels 1 to {top}").into());
    }
    Ok(())
}

/// The level an approval must reach for this attempt, if it needs one: the highest level, asked
/// by the task or carried by the model, without a default of the project or the agent role.
fn approval_needed(matrix: &Matrix, start: &Start) -> Option<u32> {
    let top = matrix.top_level();
    let top_model = [Lane::Agent, Lane::Single].into_iter().any(|lane| {
        matrix
            .models_at(top, lane)
            .iter()
            .any(|m| m.id == start.model)
    });
    let by_default = start
        .project
        .as_deref()
        .is_some_and(|p| matrix.project_is_level_5_by_default(p))
        || matrix.agent_is_level_5_by_default(&start.agent);
    ((start.level == top || top_model) && !by_default).then_some(top)
}

fn warn_skipped(content: &Content) {
    for (number, why) in &content.skipped {
        warn(&format!("journal line {number} ignored: {why}"));
    }
}

/// Now, as written in the journal and as used in a new identifier.
fn now() -> (jiff::Timestamp, String) {
    let now = jiff::Timestamp::now();
    (now, format!("{now:.3}"))
}

/// The id alone, so that `id=$(spillway-log start ...)` works.
fn print_id(id: &str, json: bool) {
    if json {
        out(&format!("{}\n", json!({ "id": id })));
    } else {
        out(&format!("{id}\n"));
    }
}

fn start(mut args: Args, path: &Path) -> Result<(), Failure> {
    let (at, text) = now();
    let start = Start {
        id: journal::new_id(at).map_err(internal)?,
        at: text,
        task: args.required("task")?,
        repo: args.required("repo")?,
        project: args.optional("project"),
        kind: args.required("type")?,
        level: args.level()?,
        model: args.required("model")?,
        agent: args.required("agent")?,
        language: args.required("language")?,
        lane: args.required("lane")?,
        picked_by: args.required("picked-by")?,
        escalated_from: args.optional("escalated-from"),
        approval: args.optional("approval"),
    };
    args.done()?;
    let event = Event::Start(start.clone());
    // Before the journal is opened: a refusal leaves no trace, not even an empty file.
    event.validate()?;
    let mut approved = start.level;
    if let Some(matrix) = matrix()? {
        declared(&matrix, start.level)?;
        if let Some(needed) = approval_needed(&matrix, &start) {
            if start.approval.is_none() {
                return Err(format!(
                    "--approval is required at level {needed} (the level or the model), unless \
                     the project (--project) or the agent role has it by default"
                )
                .into());
            }
            approved = needed;
        }
    }

    let mut journal = Journal::open(path).map_err(internal)?;
    warn_skipped(&journal.content);
    let events = || journal.content.events.iter().map(|(_, e)| e);
    if let Some(from) = &start.escalated_from {
        let found = events().any(
            |e| matches!(e, Event::Start(s) if s.id == *from && s.task == start.task && s.repo == start.repo),
        );
        if !found {
            return Err("--escalated-from is not an attempt of this task".into());
        }
    }
    if let Some(approval) = &start.approval {
        let found = events().find_map(|e| match e {
            Event::Approve(a) if a.id == *approval => Some(a),
            _ => None,
        });
        if let Some(a) = found.filter(|a| a.repo.is_none() && a.task == start.task) {
            return Err(a.without_repo_advice(&start.repo).into());
        }
        if !found.is_some_and(|a| a.is_of(&start.task, &start.repo) && a.level >= approved) {
            return Err(
                "--approval is not an approval of this task of this repository at this level"
                    .into(),
            );
        }
    }
    journal.append(&event).map_err(internal)?;
    print_id(&start.id, args.json);
    Ok(())
}

/// Open the journal to add to the attempt `id`, which must exist.
fn open_attempt(path: &Path, id: &str) -> Result<(Journal, Attempt), Failure> {
    fields::id(id)?;
    // Do not create a journal only to say that the attempt is unknown.
    if !path.exists() {
        return Err("unknown attempt id".into());
    }
    let mut journal = Journal::open(path).map_err(internal)?;
    let attempt = view::attempts(&mut journal.content).remove(id);
    warn_skipped(&journal.content);
    let attempt = attempt.ok_or("unknown attempt id")?;
    Ok((journal, attempt))
}

fn yes_no(args: &mut Args, name: &str) -> Result<bool, String> {
    let value = args.required(name)?;
    fields::one_of(&format!("--{name}"), &value, &fields::YES_NO)?;
    Ok(value == "yes")
}

fn tokens(args: &mut Args, name: &str) -> Result<Tokens, String> {
    let value = args.required(name)?;
    if value == "unknown" {
        return Ok(Tokens::Unknown(Unknown::Unknown));
    }
    cli::digits(&value)
        .map(Tokens::Count)
        .ok_or_else(|| format!("--{name} must be a whole number or unknown"))
}

fn finish(mut args: Args, path: &Path) -> Result<(), Failure> {
    let finish = Finish {
        id: args.one("attempt id")?,
        at: now().1,
        outcome: args.required("outcome")?,
        tests_first_pass: yes_no(&mut args, "tests-first-pass")?,
        attempts: args.number("attempts")?,
        escalated: yes_no(&mut args, "escalated")?,
        tokens_in: tokens(&mut args, "tokens-in")?,
        tokens_out: tokens(&mut args, "tokens-out")?,
    };
    args.done()?;
    let id = finish.id.clone();
    let event = Event::Finish(finish);
    event.validate()?;
    let (mut journal, attempt) = open_attempt(path, &id)?;
    if attempt.finish.is_some() {
        return Err("this attempt is already finished".into());
    }
    journal.append(&event).map_err(internal)?;
    if args.json {
        print_id(&id, true);
    }
    Ok(())
}

fn review(mut args: Args, path: &Path) -> Result<(), Failure> {
    let review = Review {
        id: args.one("attempt id")?,
        at: now().1,
        verdict: args.required("verdict")?,
        reviewer: args.required("reviewer")?,
    };
    args.done()?;
    let id = review.id.clone();
    let event = Event::Review(review);
    event.validate()?;
    let (mut journal, _) = open_attempt(path, &id)?;
    journal.append(&event).map_err(internal)?;
    if args.json {
        print_id(&id, true);
    }
    Ok(())
}

fn approve(mut args: Args, path: &Path) -> Result<(), Failure> {
    let (at, text) = now();
    let id = format!("apr-{}", journal::new_id(at).map_err(internal)?);
    let event = Event::Approve(Approval {
        id: id.clone(),
        at: text,
        task: args.required("task")?,
        repo: Some(args.required("repo")?),
        level: args.level()?,
        by: args.required("by")?,
        reason: args.optional("reason"),
    });
    args.done()?;
    event.validate()?;
    if let Event::Approve(approval) = &event {
        fields::secret_free("--by", &approval.by)?;
        if let Some(reason) = &approval.reason {
            fields::secret_free("--reason", reason)?;
        }
    }
    if let (Some(matrix), Event::Approve(approval)) = (matrix()?, &event) {
        declared(&matrix, approval.level)?;
    }
    let mut journal = Journal::open(path).map_err(internal)?;
    warn_skipped(&journal.content);
    journal.append(&event).map_err(internal)?;
    print_id(&id, args.json);
    Ok(())
}

fn read_attempts(path: &Path) -> Result<std::collections::BTreeMap<String, Attempt>, Failure> {
    let mut content = journal::read(path).map_err(internal)?;
    let all = view::attempts(&mut content);
    warn_skipped(&content);
    Ok(all)
}

fn show(mut args: Args, path: &Path) -> Result<(), Failure> {
    let id = args.one("attempt id")?;
    args.done()?;
    fields::id(&id)?;
    let attempt = read_attempts(path)?
        .remove(&id)
        .ok_or("unknown attempt id")?;
    if args.json {
        out(&format!("{}\n", view::json(&attempt).map_err(internal)?));
    } else {
        out(&view::text(&attempt));
    }
    Ok(())
}

fn chain(mut args: Args, path: &Path) -> Result<(), Failure> {
    let task = args.one("task id")?;
    args.done()?;
    fields::task(&task)?;
    let attempts: Vec<Attempt> = read_attempts(path)?
        .into_values()
        .filter(|a| a.start.task == task)
        .collect();
    if args.json {
        let value = json!({ "task": task, "attempts": attempts });
        out(&format!("{}\n", view::json(&value).map_err(internal)?));
    } else if attempts.is_empty() {
        out("No attempt for this task.\n");
    } else {
        let blocks: Vec<String> = attempts.iter().map(view::text).collect();
        out(&blocks.join("\n"));
    }
    Ok(())
}

/// The value of a filter, checked like the same value in the journal.
fn filter_value(
    args: &mut Args,
    name: &str,
    check: impl Fn(&str) -> Result<(), String>,
) -> Result<Option<String>, String> {
    let value = args.optional(name);
    value.as_deref().map_or(Ok(()), check)?;
    Ok(value)
}

/// The follow-up table of the local journal, or of the journals named with `--file`.
fn figures(mut args: Args, path: &Path) -> Result<(), Failure> {
    let filter = Filter {
        agent: filter_value(&mut args, "agent", |v| {
            fields::one_of("--agent", v, &fields::AGENTS)
        })?,
        language: filter_value(&mut args, "language", fields::language)?,
        level: args.optional_level()?,
        model: filter_value(&mut args, "model", fields::model)?,
        kind: filter_value(&mut args, "type", |v| {
            fields::one_of("--type", v, &fields::TYPES)
        })?,
        since: args.optional("since").map(|v| stats::day(&v)).transpose()?,
    };
    let files = std::mem::take(&mut args.files);
    args.done()?;

    let mut journals = Vec::new();
    if files.is_empty() {
        journals.push(journal::read(path).map_err(internal)?);
    }
    for (index, file) in files.iter().enumerate() {
        let file = Path::new(file);
        // A missing local journal means no attempt; a named one that is missing is a mistake.
        if !file.exists() {
            return Err(format!("--file number {} does not exist", index + 1).into());
        }
        journals.push(journal::read(file).map_err(internal)?);
    }
    let (attempts, skipped) = stats::merge(journals);
    for s in &skipped {
        let of = if files.len() > 1 {
            format!(" of --file number {}", s.journal + 1)
        } else {
            String::new()
        };
        warn(&format!("journal line {}{of} ignored: {}", s.line, s.why));
    }

    let cells = stats::table(attempts.values(), &filter);
    if args.json {
        let value = json!({ "cells": cells });
        out(&format!("{}\n", view::json(&value).map_err(internal)?));
    } else {
        out(&stats::text(&cells));
    }
    Ok(())
}
