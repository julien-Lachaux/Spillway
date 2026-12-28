//! Runs a [`Request`], whichever form it came in, and renders its result.

use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode, VersionInfo};
use spillway_common::environment::{
    CheckReport, EnvironmentInfo, EnvironmentStats, History, Kind, Limits,
};
use spillway_common::request::Request;
use spillway_engine::clean_text;

use crate::machine::Machine;
use crate::settings::{Settings, Source};
use crate::workspaces::{self, Events};
use crate::{
    engine, environment, identity, journal, local, metrics, providers, repo, requests, runs, trust,
};

const KNOWN: [&str; 32] = [
    "version",
    "environment.info",
    "environment.check",
    "environment.stats",
    "environment.request-limit",
    "environment.request-update",
    "environment.request-roles",
    "environment.request-runner",
    "environment.history",
    "repo.prepare",
    "repo.clone",
    "repo.list",
    "repo.check",
    "repo.remove",
    "repo.move",
    "group.list",
    "group.set",
    "group.sync",
    "identity.show",
    "identity.export",
    "identity.status",
    "identity.setup",
    "journal.export",
    "run.list",
    "run.output",
    "provider.show",
    "provider.set",
    "provider.set-key",
    "provider.remove",
    "trust.list",
    "trust.add",
    "trust.remove",
];

/// In the contract, but not in this version.
const PLANNED: &[&str] = &["log.list", "log.show"];

/// Longest text of a value printed for people.
const MAX_TEXT_CHARS: usize = 1000;

/// Every command a request can name.
#[cfg(test)]
pub fn all() -> impl Iterator<Item = &'static str> {
    KNOWN.into_iter().chain(workspaces::COMMANDS)
}

pub fn is_known(command: &str) -> bool {
    KNOWN.contains(&command) || workspaces::handles(command)
}

#[derive(Debug)]
pub enum Answer {
    Version(VersionInfo),
    Info(Box<EnvironmentInfo>),
    Check(CheckReport),
    Stats(EnvironmentStats),
    History(History),
    /// A result that renders itself.
    Other {
        json: Value,
        text: String,
    },
    Workspaces(workspaces::Output),
}

pub async fn run(
    machine: &Machine,
    request: &Request,
    events: &Events,
) -> Result<Answer, ContractError> {
    let command = request.command.as_str();
    if !is_known(command) {
        let why = if PLANNED.contains(&command) {
            format!("{command} is not implemented in this version")
        } else {
            format!("unknown command {command:?}")
        };
        return Err(ContractError::new(ErrorCode::UnknownCommand, why));
    }
    if workspaces::handles(command) {
        let settings = load_settings(machine);
        let output = workspaces::run(machine, settings, request, events).await;
        return output.map(Answer::Workspaces);
    }
    // These check their own arguments.
    if command.starts_with("environment.request-") {
        return request_change(machine, &load_settings(machine), request).await;
    }
    match command.split_once('.') {
        Some(("repo" | "group", _)) => {
            return repo::run(machine, &load_settings(machine), request).await
        }
        Some(("identity", _)) => {
            return identity::run(machine, &load_settings(machine), request).await
        }
        Some(("trust", _)) => return trust::run(machine, &load_settings(machine), request),
        Some(("provider", _)) => return providers::run(machine, &load_settings(machine), request),
        Some(("run", _)) => {
            return runs::run(machine, &load_settings(machine), request)
                .map(|(json, text)| Answer::Other { json, text })
        }
        _ if command == "environment.history" => {
            return metrics::history::run(machine, request).map(Answer::History)
        }
        _ if command == "journal.export" => {
            return journal::export(machine, request)
                .map(|(json, text)| Answer::Other { json, text })
        }
        _ => request.allow_args(&[])?,
    }
    match command {
        "version" => Ok(Answer::Version(VersionInfo::current())),
        "environment.stats" => environment::stats(machine).await.map(Answer::Stats),
        "environment.info" => {
            let settings = load_settings(machine);
            let engine = engine::build(machine, &settings)?;
            environment::info(machine, &settings, engine.as_ref())
                .map(|info| Answer::Info(Box::new(info)))
        }
        "environment.check" => {
            let settings = load_settings(machine);
            let engine = engine::build(machine, &settings)?;
            let report = environment::check(machine, &settings, engine.as_ref()).await;
            Ok(Answer::Check(report))
        }
        other => Err(ContractError::new(
            ErrorCode::Internal,
            format!("{other} has no implementation"),
        )),
    }
}

/// The `environment.request-*` commands. A local environment owns its files and applies them at
/// once; a remote one drops a request for the root service.
async fn request_change(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<Answer, ContractError> {
    if settings.kind == Kind::Local {
        if request.command != "environment.request-limit" {
            let (kind, value) = local::requests::run(machine, settings, request).await?;
            let text = row("APPLIED", &format!("{kind} {value}"));
            let json = json!({ "request": { "kind": kind, "value": value, "state": "done" } });
            return Ok(Answer::Other { json, text });
        }
        let limits = local::limit::run(machine, settings, request)?;
        let text = limit_rows(&limits);
        return Ok(Answer::Other {
            json: json!({ "limits": limits }),
            text,
        });
    }
    let asked = requests::asked(request)?;
    if !matches!(settings.source, Source::Read(_)) {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "the settings file cannot be read",
        ));
    }
    requests::submit(machine, settings, &asked)?;
    let kind = asked.kind().name();
    let value = asked.value();
    let mut answer = json!({ "request": { "kind": kind, "value": value, "state": "pending" } });
    let mut text = row("REQUESTED", &format!("{kind} {value}"));
    if request.command == "environment.request-limit" {
        // Still the old ones: the service applies the request.
        let limits = environment::limits(settings);
        text += &limit_rows(&limits);
        answer["limits"] = json!(limits);
    }
    Ok(Answer::Other { json: answer, text })
}

fn limit_rows(limits: &Limits) -> String {
    let mut text = row("MAX WORKSPACES", &limits.max_workspaces.to_string());
    if let Some(max) = limits.max_runs {
        text += &row("MAX RUNS", &max.to_string());
    }
    text
}

fn load_settings(machine: &Machine) -> Settings {
    let settings = Settings::load(machine);
    for line in settings.log_lines() {
        crate::log(&line);
    }
    settings
}

impl Answer {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Version(v) => json!(v),
            Self::Info(i) => json!(i),
            Self::Check(c) => json!(c),
            Self::Stats(s) => json!(s),
            Self::History(h) => json!(h),
            Self::Other { json, .. } => json.clone(),
            Self::Workspaces(w) => json!(w),
        }
    }

    /// Plain text, readable without colour. Ends with a line ending.
    pub fn to_text(&self) -> String {
        match self {
            Self::Other { text, .. } => text.clone(),
            Self::Version(v) => format!("{}\n", json!(v)),
            Self::Info(i) => info_text(i),
            Self::Workspaces(w) => w.to_text(),
            Self::History(h) => history_text(h),
            Self::Check(report) => report
                .checks
                .iter()
                .map(|c| {
                    let state = if c.ok { "ok" } else { "FAILED" };
                    row(&format!("{state:<8}{}", c.id.as_str()), &c.message)
                })
                .collect(),
            Self::Stats(s) => [
                row("CPU", &format!("{} % of {} CPUs", s.cpu_percent, s.cpus)),
                row(
                    "MEMORY",
                    &format!("{} of {}", gib(s.mem_used_bytes), gib(s.mem_total_bytes)),
                ),
                row("SAMPLED AT", &s.sampled_at),
            ]
            .concat(),
        }
    }
}

pub fn row(name: &str, value: &str) -> String {
    format!("{name:<20}{}\n", clean_text(value, MAX_TEXT_CHARS))
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / f64::from(1u32 << 30))
}

fn history_text(history: &History) -> String {
    let mut text = row("STEP", &format!("{} s", history.step));
    for point in &history.points {
        text += &row(
            &format!("{} ", point.time),
            &format!(
                "CPU {} % (max {} %), memory {} (max {})",
                point.cpu_percent_mean,
                point.cpu_percent_max,
                gib(point.mem_used_bytes_mean),
                gib(point.mem_used_bytes_max),
            ),
        );
    }
    text
}

fn info_text(info: &EnvironmentInfo) -> String {
    let or = |value: Option<String>, none: &str| value.unwrap_or_else(|| none.to_string());
    let limit = |max: u32, ceiling: Option<u32>| match ceiling {
        Some(ceiling) => format!("{max} (ceiling {ceiling})"),
        None => max.to_string(),
    };
    let kind = json!(info.kind);
    let roles = info.roles.as_ref().map(|roles| {
        let names: Vec<_> = roles.iter().map(|r| r.as_str()).collect();
        names.join(", ")
    });
    let mut text = [
        row("NAME", &info.name),
        row("KIND", kind.as_str().unwrap_or_default()),
        row("ROLES", &or(roles, "(not declared)")),
        row("RUNNER", &or(info.runner.clone(), "(none)")),
        row("OS", &or(info.os.clone(), "(unknown)")),
        row("ENGINE", &or(info.engine.clone(), "(none)")),
        row("VERSION", &info.version),
        row("DOMAIN", &format!("{} ({})", info.domain, info.url_scheme)),
        row(
            "WORKSPACES",
            &or(info.usage.workspaces.map(|n| n.to_string()), "(unknown)"),
        ),
        row(
            "MAX WORKSPACES",
            &limit(info.limits.max_workspaces, info.limits.ceiling),
        ),
    ]
    .concat();
    if let Some(max) = info.limits.max_runs {
        text += &row("MAX RUNS", &limit(max, info.limits.runs_ceiling));
    }
    let update = info.auto_update.map(|u| u.as_str().to_string());
    text += &row("AUTO UPDATE", &or(update, "(invalid setting)"));
    if let Some(update) = &info.update {
        let state = json!(update.state);
        let mut value = format!("{} {}", update.version, state.as_str().unwrap_or_default());
        if let Some(why) = &update.message {
            value = format!("{value}: {why}");
        }
        text += &row("UPDATE", &value);
    }
    let operator = if info.operator_set {
        "set"
    } else {
        "(not set)"
    };
    text += &row("OPERATOR", operator);
    for warning in &info.warnings {
        text += &row("WARNING", &warning.message);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use spillway_common::environment::{Check, CheckId};

    #[test]
    fn text_for_people_cannot_drive_the_terminal_or_forge_a_line() {
        let answer = Answer::Check(CheckReport {
            checks: vec![Check {
                id: CheckId::Engine,
                ok: false,
                message: "down\u{1b}[2J\nok      proxy".into(),
            }],
        });
        assert_eq!(
            answer.to_text(),
            "FAILED  engine      down[2Jok      proxy\n"
        );
    }

    #[test]
    fn a_command_is_known_or_planned_not_both() {
        assert!(PLANNED.iter().all(|c| !is_known(c)));
    }
}
