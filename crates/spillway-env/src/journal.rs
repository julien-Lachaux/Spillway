//! `journal.export`: the events of this environment's attempt journal, so that the workstation
//! builds one report for all environments. Read-only (class R): nothing is created or changed.

use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::Request;
use spillway_log::event::{instant, Event};
use spillway_log::{journal, stats};

use crate::machine::Machine;

/// Where `spillway-log` writes, from the home folder.
const JOURNAL: &str = ".local/state/spillway/attempts.jsonl";

/// What follows `journal export` on the command line.
pub fn from_cli(rest: &[&str]) -> Result<Map<String, Value>, String> {
    match rest {
        [] => Ok(Map::new()),
        ["--since", day] => Ok(Map::from_iter([("since".into(), json!(day))])),
        ["--since"] => Err("--since needs a value".into()),
        _ => Err("journal export only takes --since YYYY-MM-DD".into()),
    }
}

/// `{"events":[...],"skipped":n}`, and the events as journal lines for people.
pub fn export(machine: &Machine, request: &Request) -> Result<(Value, String), ContractError> {
    request.allow_args(&["since"])?;
    let since = match request.args.get("since") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .and_then(|day| stats::day(day).ok())
                .ok_or_else(|| ContractError::invalid("`since` must be a day, YYYY-MM-DD"))?,
        ),
    };
    // A journal that cannot be read is a failure, never an empty answer.
    let failed = |why: String| ContractError::new(ErrorCode::RuntimeError, why);
    let path = machine
        .in_home(JOURNAL)
        .ok_or_else(|| failed("the home folder cannot be found (HOME)".into()))?;
    let content =
        journal::read(&path).map_err(|e| failed(format!("cannot read the journal: {e}")))?;

    // An attempt is kept or left out as a whole, by the day it started.
    let starts: std::collections::HashMap<&str, &str> = content
        .events
        .iter()
        .filter_map(|(_, event)| match event {
            Event::Start(s) => Some((s.id.as_str(), s.at.as_str())),
            _ => None,
        })
        .collect();
    let kept = |event: &Event| {
        let Some(since) = since else { return true };
        let at = match event {
            Event::Start(s) => &s.at,
            Event::Finish(f) => starts.get(f.id.as_str()).copied().unwrap_or(&f.at),
            Event::Review(r) => starts.get(r.id.as_str()).copied().unwrap_or(&r.at),
            Event::Approve(a) => &a.at,
        };
        instant(at).is_ok_and(|at| at >= since)
    };
    let mut events = Vec::new();
    let mut text = String::new();
    for (_, event) in content.events.iter().filter(|(_, e)| kept(e)) {
        let internal =
            |e: serde_json::Error| ContractError::new(ErrorCode::Internal, e.to_string());
        let line = event.to_line().map_err(internal)?;
        events.push(serde_json::from_str::<Value>(&line).map_err(internal)?);
        text.push_str(&line);
    }
    let skipped = content.skipped.len();
    if skipped > 0 {
        crate::log(&format!(
            "{skipped} unreadable line(s) of the journal skipped"
        ));
    }
    Ok((json!({"events": events, "skipped": skipped}), text))
}
