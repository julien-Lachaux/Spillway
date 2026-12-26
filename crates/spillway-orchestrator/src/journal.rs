//! What the orchestrator writes in the attempt journal of its own machine: it is the session
//! wrapper, so an attempt that cannot be recorded must not run.

use std::path::Path;

use spillway_log::event::{Approval, Event, Finish, Review, Start, Tokens, Unknown};
use spillway_log::journal::{self, Journal};

pub fn now_text(now: jiff::Timestamp) -> String {
    now.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn append(path: &Path, event: &Event) -> Result<(), String> {
    Journal::open(path)
        .map_err(|e| format!("cannot open the journal: {e}"))?
        .append(event)
}

/// `start`; `event.id` is filled here and returned.
pub fn start(path: &Path, now: jiff::Timestamp, mut event: Start) -> Result<String, String> {
    event.id = journal::new_id(now)?;
    event.at = now_text(now);
    let id = event.id.clone();
    append(path, &Event::Start(event))?;
    Ok(id)
}

pub struct Ended<'a> {
    pub id: &'a str,
    pub outcome: &'a str,
    pub tests_first_pass: bool,
    pub attempts: u64,
    pub escalated: bool,
    pub tokens: (Option<u64>, Option<u64>),
}

pub fn finish(path: &Path, now: jiff::Timestamp, ended: Ended<'_>) -> Result<(), String> {
    let tokens = |count: Option<u64>| {
        count
            .filter(|n| *n <= spillway_log::fields::MAX_TOKENS)
            .map_or(Tokens::Unknown(Unknown::Unknown), Tokens::Count)
    };
    append(
        path,
        &Event::Finish(Finish {
            id: ended.id.into(),
            at: now_text(now),
            outcome: ended.outcome.into(),
            tests_first_pass: ended.tests_first_pass,
            attempts: ended.attempts,
            escalated: ended.escalated,
            tokens_in: tokens(ended.tokens.0),
            tokens_out: tokens(ended.tokens.1),
        }),
    )
}

/// `review`: one round on the attempt `id`.
pub fn review(
    path: &Path,
    now: jiff::Timestamp,
    id: &str,
    verdict: &str,
    reviewer: &str,
) -> Result<(), String> {
    append(
        path,
        &Event::Review(Review {
            id: id.into(),
            at: now_text(now),
            verdict: verdict.into(),
            reviewer: reviewer.into(),
        }),
    )
}

/// `approve`; returns the identifier of the approval.
pub fn approve(
    path: &Path,
    now: jiff::Timestamp,
    task: &str,
    repo: &str,
    level: u32,
    by: &str,
    reason: Option<&str>,
) -> Result<String, String> {
    let id = journal::new_id(now)?;
    append(
        path,
        &Event::Approve(Approval {
            id: id.clone(),
            at: now_text(now),
            task: task.into(),
            repo: Some(repo.into()),
            level,
            by: by.into(),
            reason: reason.map(String::from),
        }),
    )?;
    Ok(id)
}

/// The approval recorded under this id for this task of this repository.
pub fn approval(path: &Path, id: &str, task: &str, repo: &str) -> Result<Option<Approval>, String> {
    let content = journal::read(path).map_err(|e| format!("cannot read the journal: {e}"))?;
    Ok(content
        .events
        .into_iter()
        .find_map(|(_, event)| match event {
            Event::Approve(a) if a.id == id && a.is_of(task, repo) => Some(a),
            _ => None,
        }))
}

/// Have the approval an attempt names in the journal too, for its readers: the operator account
/// records it elsewhere.
pub fn keep_approval(path: &Path, approval: &Approval) -> Result<(), String> {
    let repo = approval.repo.as_deref().unwrap_or_default();
    if self::approval(path, &approval.id, &approval.task, repo)?.is_none() {
        append(path, &Event::Approve(approval.clone()))?;
    }
    Ok(())
}
