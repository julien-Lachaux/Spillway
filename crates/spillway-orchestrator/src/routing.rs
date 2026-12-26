//! `spillway-orchestrator routing pick`: one model on stdout, the reason on stderr. The rules
//! are in `spillway-routing`; this reads the matrix, checks the approval in the journal and
//! prints.

use std::io::Write;
use std::process::ExitCode;

use serde_json::json;
use spillway_log::event::Event;
use spillway_log::journal;
use spillway_routing::{
    default_path, is_project_id, load, plain, Lane, Level5, LoadError, Matrix, Pick, PickRequest,
    PickedBy, Refusal, AGENT_ROLES,
};

/// Version of the `--json` output.
const CONTRACT: u32 = 1;
const EXIT_INTERNAL: u8 = 1;
const EXIT_INVALID: u8 = 2;
const EXIT_NO_MODEL: u8 = 4;
const EXIT_APPROVAL: u8 = 5;

const HELP: &str = "\
spillway-orchestrator routing: choose the model of a task

Usage: spillway-orchestrator routing pick --level <n> --lane agent|single --project <id>
       [--agent <role>] [--task <id> --repo <owner/repo> --approval <approval-id>]
       [--failures <n>] [--exclude <model>,...] [--json]

Options:
  --level <n>           level of the task, from its brief
  --lane agent|single   agent session, or one request
  --project <id>        project of the task; private unless the matrix says otherwise
  --agent <role>        agent role of the task
  --task <id>           task id, needed with --approval
  --repo <owner/repo>   repository of the task, needed with --approval
  --approval <id>       approval recorded by 'spillway-log approve' for this task of this
                        repository
  --failures <n>        failed attempts so far (red tests or refused review)
  --exclude <models>    models out of quota, unreachable or already failed
  --json                print one JSON object on stdout
  -h, --help            print this help

The matrix is spillway/routing.toml under $XDG_CONFIG_HOME or ~/.config (%APPDATA% on
Windows).

Exit status: 0 done, 2 invalid input, 4 no model available (the task waits),
5 approval required and missing, 1 internal error.
";

struct Options {
    level: u32,
    lane: Lane,
    project: String,
    agent: Option<String>,
    task: Option<String>,
    repo: Option<String>,
    approval: Option<String>,
    failures: u32,
    exclude: Vec<String>,
    json: bool,
}

/// `None` when help is asked for. No error repeats a value: it may come from a model.
fn options(args: Vec<std::ffi::OsString>) -> Result<Option<Options>, String> {
    let mut words = Vec::new();
    for arg in args {
        words.push(
            arg.into_string()
                .map_err(|_| "the arguments must be UTF-8")?,
        );
    }
    if words.iter().any(|w| w == "-h" || w == "--help") {
        return Ok(None);
    }
    let mut words = words.into_iter();
    if words.next().as_deref() != Some("pick") {
        return Err("expected 'pick'".into());
    }
    let (mut level, mut lane, mut project, mut agent) = (None, None, None, None);
    let (mut task, mut approval, mut failures) = (None, None, None);
    let mut repo = None;
    let mut exclude = Vec::new();
    let mut json = false;
    while let Some(word) = words.next() {
        if word == "--json" {
            json = true;
            continue;
        }
        let slot = match word.as_str() {
            "--level" => &mut level,
            "--lane" => &mut lane,
            "--project" => &mut project,
            "--agent" => &mut agent,
            "--task" => &mut task,
            "--repo" => &mut repo,
            "--approval" => &mut approval,
            "--failures" => &mut failures,
            "--exclude" => {
                let value = words.next().ok_or("--exclude needs a value")?;
                exclude.extend(value.split(',').filter(|s| !s.is_empty()).map(String::from));
                continue;
            }
            _ => return Err("unknown argument".into()),
        };
        let value = words
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or_else(|| format!("{word} needs a value"))?;
        if slot.replace(value).is_some() {
            return Err(format!("{word} is given twice"));
        }
    }
    let number = |name: &str, value: &str| {
        value
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| value.parse::<u32>().ok())
            .flatten()
            .ok_or_else(|| format!("{name} must be a whole number"))
    };
    let level = number("--level", &level.ok_or("--level is required")?)?;
    let lane = match lane.ok_or("--lane is required")?.as_str() {
        "agent" => Lane::Agent,
        "single" => Lane::Single,
        _ => return Err("--lane takes 'agent' or 'single'".into()),
    };
    let project = project.ok_or("--project is required")?;
    if !is_project_id(&project) {
        return Err("--project is not a project identifier".into());
    }
    if agent.as_deref().is_some_and(|a| !AGENT_ROLES.contains(&a)) {
        return Err(format!(
            "--agent must be one of: {}",
            AGENT_ROLES.join(", ")
        ));
    }
    if let Some(task) = &task {
        spillway_log::fields::task(task)?;
    }
    if let Some(repo) = &repo {
        spillway_log::fields::repo(repo)?;
    }
    if let Some(approval) = &approval {
        spillway_log::fields::id(approval)?;
        if task.is_none() || repo.is_none() {
            return Err("--approval needs --task and --repo".into());
        }
    }
    let failures = failures.map_or(Ok(0), |v| number("--failures", &v))?;
    Ok(Some(Options {
        level,
        lane,
        project,
        agent,
        task,
        repo,
        approval,
        failures,
        exclude,
        json,
    }))
}

struct Failure {
    code: u8,
    message: String,
}

fn fail(code: u8, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
    }
}

fn matrix() -> Result<Matrix, Failure> {
    let path = default_path(&|name| std::env::var_os(name))
        .map_err(|_| fail(EXIT_INVALID, "cannot find the configuration folder."))?;
    load(&path).map_err(|e| match e {
        LoadError::Unusable(m) => fail(EXIT_INVALID, m),
        LoadError::Io(m) => fail(EXIT_INTERNAL, m),
        LoadError::Invalid(_) => fail(
            EXIT_INVALID,
            "the matrix is refused: run 'spillway routing check'.",
        ),
    })
}

/// The level of the approval recorded in this machine's journal under this id, for this task of
/// this repository.
fn approved_level(id: &str, task: &str, repo: &str) -> Result<u32, Failure> {
    let path = journal::default_path().map_err(|m| fail(EXIT_INTERNAL, m))?;
    let content = journal::read(&path)
        .map_err(|e| fail(EXIT_INTERNAL, format!("cannot read the journal: {e}")))?;
    let found = content.events.iter().find_map(|(_, event)| match event {
        Event::Approve(a) if a.id == id && a.task == task => Some(a),
        _ => None,
    });
    match found {
        Some(a) if a.is_of(task, repo) => Ok(a.level),
        Some(a) if a.repo.is_none() => Err(fail(EXIT_INVALID, a.without_repo_advice(repo))),
        _ => Err(fail(
            EXIT_INVALID,
            "--approval is not an approval of this task of this repository.",
        )),
    }
}

fn reason(o: &Options, pick: &Pick) -> String {
    let mut reason = format!(
        "level {}, {} lane, {} access",
        pick.model.level,
        pick.model.lane.word(),
        pick.model.access.word()
    );
    reason.push_str(match pick.picked_by {
        PickedBy::FallbackUp => "; nothing left at the level of the task, went up",
        PickedBy::Escalation => "; moved up after failures",
        PickedBy::Matrix => "; first available of the level",
    });
    if pick.capped {
        reason.push_str("; failures cannot move it above the highest level");
    }
    reason.push_str(&match pick.level_5 {
        Some(Level5::ProjectDefault) => "; top level by default of the project".into(),
        Some(Level5::RoleDefault) => "; top level by default of the agent role".into(),
        Some(Level5::Approval) => format!(
            "; top level approved ({})",
            o.approval.as_deref().unwrap_or_default()
        ),
        None => String::new(),
    });
    if pick.private {
        reason.push_str("; private project: only models allowed for private code");
    }
    reason
}

fn refusal(refusal: Refusal) -> Failure {
    match refusal {
        Refusal::UnknownLevel { top } => fail(
            EXIT_INVALID,
            format!("unknown level: the matrix has levels 1 to {top}."),
        ),
        Refusal::ApprovalRequired { level } => fail(
            EXIT_APPROVAL,
            format!("level {level} needs the operator's approval ('spillway-log approve')."),
        ),
        Refusal::NoModel { from, private } => fail(
            EXIT_NO_MODEL,
            format!(
                "no model available from level {from}{}: the task waits.",
                if private { " for private code" } else { "" }
            ),
        ),
    }
}

/// A closed pipe is not an error.
fn print(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn pick(o: &Options) -> Result<(), Failure> {
    let matrix = matrix()?;
    let approved_level = match (&o.approval, &o.task, &o.repo) {
        (Some(id), Some(task), Some(repo)) => Some(approved_level(id, task, repo)?),
        _ => None,
    };
    let pick = matrix
        .pick(&PickRequest {
            level: o.level,
            lane: o.lane,
            project: &o.project,
            agent: o.agent.as_deref(),
            approved_level,
            failures: o.failures,
            exclude: &o.exclude,
        })
        .map_err(refusal)?;
    let reason = reason(o, &pick);
    if o.json {
        let m = pick.model;
        print(
            &json!({"contract": CONTRACT, "ok": true, "model": m.id, "provider": m.provider,
                    "access": m.access.word(), "level": m.level, "lane": m.lane.word(),
                    "picked_by": pick.picked_by.word(), "private": pick.private,
                    "reason": reason})
            .to_string(),
        );
    } else {
        print(&pick.model.id);
    }
    let _ = writeln!(std::io::stderr(), "{}", plain(&reason));
    Ok(())
}

pub fn run(args: Vec<std::ffi::OsString>) -> ExitCode {
    let o = match options(args) {
        Ok(Some(o)) => o,
        Ok(None) => {
            let _ = std::io::stdout().write_all(HELP.as_bytes());
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!(
                "spillway-orchestrator routing: {message} (see 'spillway-orchestrator routing --help')"
            );
            return ExitCode::from(EXIT_INVALID);
        }
    };
    match pick(&o) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { code, message }) => {
            if o.json {
                print(
                    &json!({"contract": CONTRACT, "ok": false, "code": code, "message": message})
                        .to_string(),
                );
            }
            eprintln!("spillway-orchestrator routing: {message}");
            ExitCode::from(code)
        }
    }
}
