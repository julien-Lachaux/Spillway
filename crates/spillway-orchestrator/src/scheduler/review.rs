//! The review of an attempt: `review-code`, then `review-security`, each a session in the same
//! workspace, after the author's has ended, with another model than the author's.
//!
//! The verdict is the last line the reviewer prints. It must carry a code chosen for this round,
//! so that nothing the author left in the repository passes for it. What a reviewer prints is
//! untrusted all the same.

use serde_json::{json, Value};
use spillway_common::envelope::ErrorCode;
use spillway_common::repository::IsolationRequired;
use spillway_log::fields;
use spillway_routing::{Lane, PickRequest, Refusal};

use super::{
    after, ahead, clean, definition, journal, max_attempts, note, owner_repo, progress,
    session_timeout, Scheduler, COOLDOWN_SECONDS, OPERATOR_SECONDS, RETRY_SECONDS,
    STOP_GRACE_SECONDS,
};
use crate::approval;
use crate::environments::CallError;
use crate::error::Failure;
use crate::store::Project;
use crate::task::{Change, Review, Reviewing, State, Task, WaitingReason};

/// Both active in every project unless its overlay says otherwise, which cannot be read yet.
const ROLES: [&str; 2] = ["review-code", "review-security"];
/// Review sessions in a row without a verdict before the operator is asked.
const MAX_SILENT: u32 = 3;
const LOG_TAIL: u32 = 200;
const MAX_REMARKS: usize = 50;

pub(super) fn step(scheduler: &Scheduler<'_>, task: Task) -> Result<(), Failure> {
    if task.waiting_reason != Some(WaitingReason::Reviewer) {
        return Ok(());
    }
    let now = (scheduler.now)();
    let Some(project) = scheduler.scheduled(&task.project)? else {
        return Ok(());
    };
    match &task.reviewing {
        Some(reviewing) if reviewing.model.is_some() => poll(scheduler, task, &project),
        _ if task.not_before.as_deref().is_some_and(|t| ahead(t, now)) => Ok(()),
        _ => start(scheduler, task, &project),
    }
}

/// Look again later.
fn later(scheduler: &Scheduler<'_>, task: &Task, seconds: i64, why: String) -> Result<(), Failure> {
    let now = (scheduler.now)();
    scheduler.commit(task, |t| {
        t.not_before = Some(after(now, seconds));
        if t.log.last().is_none_or(|e| e.message != why) {
            note(t, &now.to_string(), &why);
        }
        Ok(())
    })?;
    Ok(())
}

fn head(scheduler: &Scheduler<'_>, task: &Task, base: &str) -> Result<String, CallError> {
    let args = json!({"slug": task.workspace, "base": base});
    let changes = scheduler.call(&task.environment, "workspace.changes", args)?;
    Ok(changes["commit"].as_str().unwrap_or_default().to_string())
}

/// Whether `commit` is the one that the reviews before this one read, and the tests. Otherwise the
/// task looks again later.
fn unchanged(scheduler: &Scheduler<'_>, task: &Task, commit: &str) -> Result<bool, Failure> {
    if task.tested.as_ref().is_some_and(|tested| tested != commit) {
        let why = "the branch changed since its tests passed".into();
        later(scheduler, task, OPERATOR_SECONDS, why)?;
        return Ok(false);
    }
    let read = task.reviewing.as_ref().filter(|r| r.step > 0);
    if read.is_none_or(|r| r.commit.is_empty() || r.commit == commit) {
        return Ok(true);
    }
    // No tests to compare with: the reviews start again on what is there now.
    let now = (scheduler.now)();
    scheduler.commit(task, |t| {
        t.reviewing = None;
        t.not_before = Some(after(now, OPERATOR_SECONDS));
        let why = "the branch changed between its reviews: they start again";
        note(t, &now.to_string(), why);
        Ok(())
    })?;
    Ok(false)
}

fn start(scheduler: &Scheduler<'_>, task: Task, project: &Project) -> Result<(), Failure> {
    let now = (scheduler.now)();
    let (Some(slug), Some(author)) = (task.workspace.clone(), task.attempts.last().cloned()) else {
        return scheduler.fail(&task, "inconsistent", "a review without work".into());
    };
    let step = task.reviewing.as_ref().map_or(0, |r| r.step);
    let silent = task.reviewing.as_ref().map_or(0, |r| r.silent);
    let Some(role) = ROLES.get(step) else {
        return Ok(());
    };
    let matrix = match (scheduler.matrix)() {
        Ok(matrix) => matrix,
        Err(e) => return later(scheduler, &task, RETRY_SECONDS, e.message),
    };
    let configured = scheduler.configured(&task.environment);
    let Some(Cloned {
        project: cloned,
        repo,
        base,
        required,
    }) = repository(scheduler, &task)
    else {
        return later(
            scheduler,
            &task,
            RETRY_SECONDS,
            "the repository cannot be read".into(),
        );
    };
    let definition = match definition::read(scheduler, &task.environment, &cloned, &base, false) {
        Ok(definition) => definition,
        Err(why) => return later(scheduler, &task, RETRY_SECONDS, why),
    };
    if let Some(why) = definition.hold.clone() {
        return later(scheduler, &task, OPERATOR_SECONDS, why);
    }
    // A role the project turns off is passed over.
    if !definition.active(role) {
        let commit = match head(scheduler, &task, &base) {
            Ok(commit) => commit,
            Err(e) => return later(scheduler, &task, RETRY_SECONDS, said(&e)),
        };
        if !unchanged(scheduler, &task, &commit)? {
            return Ok(());
        }
        scheduler.commit(&task, |t| {
            if step + 1 < ROLES.len() {
                t.reviewing = Some(Reviewing {
                    step: step + 1,
                    model: None,
                    started_at: None,
                    code: String::new(),
                    commit: String::new(),
                    silent: 0,
                });
                Ok(())
            } else {
                t.reviewing = None;
                t.accepted = Some(commit);
                t.progress = progress(4);
                t.apply(Change::Wait(WaitingReason::Publication))
            }
        })?;
        return Ok(());
    }
    // Once an attempt was made at the top level, so is what is read of it.
    let top_level = task.level.max(author.level) >= matrix.top_level();
    if let Some(why) = definition.exposed(&task.project, required, top_level) {
        return later(scheduler, &task, OPERATOR_SECONDS, why);
    }
    let (approval, unknown) =
        match approval::of_task(scheduler.store, scheduler.journal, &task, &repo)? {
            Ok(approval) => (approval, None),
            Err(why) => (None, Some(why)),
        };
    // Never the author's model, nor one in trouble.
    let mut exclude = vec![author.model.clone()];
    exclude.extend(
        scheduler
            .store
            .cooldowns()?
            .into_iter()
            .filter(|(_, until)| ahead(until, now))
            .map(|(model, _)| model),
    );
    let pick = loop {
        let pick = matrix.pick(&PickRequest {
            level: task.level,
            lane: Lane::Agent,
            project: &task.project,
            agent: Some(role),
            approved_level: approval.as_ref().map(|a| a.level),
            failures: 0,
            exclude: &exclude,
        });
        match pick {
            Ok(p) if !configured.contains(&p.model.provider) => exclude.push(p.model.id.clone()),
            other => break other,
        }
    };
    let pick = match pick {
        Ok(pick) => pick,
        Err(refusal) => {
            let why = match refusal {
                Refusal::ApprovalRequired { .. } => match unknown {
                    Some(why) => format!("the review needs `task.approve`: {why}"),
                    None => "the review needs `task.approve`".into(),
                },
                _ => "no model other than the author's can review".into(),
            };
            return later(scheduler, &task, RETRY_SECONDS, why);
        }
    };
    let commit = match head(scheduler, &task, &base) {
        Ok(commit) => commit,
        Err(e) => return later(scheduler, &task, RETRY_SECONDS, said(&e)),
    };
    if !unchanged(scheduler, &task, &commit)? {
        return Ok(());
    }
    let code = spillway_log::journal::new_id(now)
        .map_err(Failure::runtime)?
        .rsplit('-')
        .next()
        .unwrap_or_default()
        .to_string();
    let model = pick.model.id.clone();
    let provider = pick.model.provider.clone();
    let brief = brief(&task, role, &base, &code);
    let committed = scheduler.commit(&task, |t| {
        t.not_before = None;
        t.reviewing = Some(Reviewing {
            step,
            model: Some(model.clone()),
            started_at: Some(now.to_string()),
            code,
            commit,
            silent,
        });
        t.review = Some(Review {
            reviewer: model.clone(),
            state: "running".into(),
            remarks: Vec::new(),
            workspace: t.workspace.clone(),
        });
        note(t, &now.to_string(), format!("{role} with {model}"));
        Ok(())
    })?;
    let Some(reviewing) = committed else {
        return Ok(());
    };
    let mut args = json!({
        "slug": slug, "role": role, "provider": provider, "model": model, "brief": brief,
        "attempt": author.number, "timeout_seconds": session_timeout(project),
    });
    // As for the author: an environment that does not tell the rule refuses the argument.
    if top_level && required.is_some() {
        args["top_level"] = true.into();
    }
    let answer = scheduler.call(&task.environment, "agent.start", args);
    match answer {
        Ok(_) => {
            // Stopped while it was starting, alone or with its project.
            let now = scheduler.store.task(&task.id)?;
            if now.state != State::Review || now.reviewing.is_none_or(|r| r.model.is_none()) {
                let slug = json!({ "slug": slug });
                let _ = scheduler.call(&task.environment, "agent.stop", slug);
            }
            Ok(())
        }
        // It may run: the next look says.
        Err(CallError::Unreachable(_)) => Ok(()),
        Err(e) => no_verdict(scheduler, &reviewing, &said(&e)),
    }
}

fn said(error: &CallError) -> String {
    match error {
        CallError::Unreachable(why) => format!("no answer: {why}"),
        CallError::Refused(e) => format!("{}: {}", e.code, e.message),
    }
}

/// The task's repository on its environment, asked again.
struct Cloned {
    /// `[<group>/]<project>`: how the environment names the clone.
    project: String,
    /// `owner/repo`: how an approval names it.
    repo: String,
    /// The branch the work is compared with.
    base: String,
    /// Which of its agents must be isolated.
    required: Option<IsolationRequired>,
}

fn repository(scheduler: &Scheduler<'_>, task: &Task) -> Option<Cloned> {
    let list = scheduler
        .call(&task.environment, "repo.list", json!({}))
        .ok()?;
    list["repositories"].as_array()?.iter().find_map(|r| {
        let project = r["project"].as_str()?;
        (project.rsplit('/').next() == Some(task.project.as_str())).then(|| Cloned {
            project: project.to_string(),
            repo: owner_repo(r["remote"].as_str().unwrap_or_default()).to_string(),
            base: r["default_branch"].as_str().unwrap_or("main").to_string(),
            required: serde_json::from_value(r["isolation_required"].clone())
                .ok()
                .flatten(),
        })
    })
}

/// A session that gave no verdict: not a refusal. Try another, then ask the operator.
fn no_verdict(scheduler: &Scheduler<'_>, task: &Task, why: &str) -> Result<(), Failure> {
    let now = (scheduler.now)();
    scheduler.commit(task, |t| {
        let Some(reviewing) = &mut t.reviewing else {
            return Ok(());
        };
        reviewing.model = None;
        reviewing.started_at = None;
        reviewing.silent += 1;
        let many = reviewing.silent >= MAX_SILENT;
        if many {
            reviewing.silent = 0;
        }
        if let Some(review) = &mut t.review {
            review.state = "no_verdict".into();
        }
        t.not_before = Some(after(now, if many { OPERATOR_SECONDS } else { 0 }));
        note(
            t,
            &now.to_string(),
            format!("review without verdict: {why}"),
        );
        Ok(())
    })?;
    Ok(())
}

fn poll(scheduler: &Scheduler<'_>, task: Task, project: &Project) -> Result<(), Failure> {
    let now = (scheduler.now)();
    let (Some(slug), Some(author), Some(reviewing)) = (
        task.workspace.clone(),
        task.attempts.last().cloned(),
        task.reviewing.clone(),
    ) else {
        return Ok(());
    };
    let (Some(model), Some(role)) = (reviewing.model.clone(), ROLES.get(reviewing.step)) else {
        return Ok(());
    };
    let args = json!({ "slug": slug });
    let session = match scheduler.call(&task.environment, "agent.show", args.clone()) {
        Ok(session) => session,
        Err(CallError::Refused(e)) if e.code == ErrorCode::UnknownWorkspace => {
            return scheduler.fail(&task, "workspace_gone", "the workspace is gone".into());
        }
        Err(_) => return Ok(()),
    };
    if session["attempt"].as_u64() != Some(u64::from(author.number))
        || session["role"].as_str() != Some(role)
    {
        return no_verdict(scheduler, &task, "the session is gone");
    }
    if session["state"] == "running" {
        let limit = i64::try_from(session_timeout(project)).unwrap_or(i64::MAX);
        let over = reviewing
            .started_at
            .as_deref()
            .and_then(|at| at.parse::<jiff::Timestamp>().ok())
            .is_some_and(|at| {
                now.duration_since(at).as_secs() > limit.saturating_add(STOP_GRACE_SECONDS)
            });
        if over {
            let _ = scheduler.call(&task.environment, "agent.stop", args);
        }
        return Ok(());
    }
    let outcome = session["outcome"].as_str().unwrap_or_default();
    if outcome != "done" {
        if outcome == "quota" || (outcome == "error" && session["exit_code"].is_i64()) {
            let _writing = scheduler
                .writer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut cooldowns = scheduler.store.cooldowns()?;
            cooldowns.insert(model, after(now, COOLDOWN_SECONDS));
            scheduler.store.save_cooldowns(&cooldowns)?;
        }
        return no_verdict(scheduler, &task, &format!("the session ended: {outcome}"));
    }
    let tail = json!({"slug": slug, "tail": LOG_TAIL});
    let lines: Vec<String> = match scheduler.call(&task.environment, "agent.logs", tail) {
        Ok(logs) => logs["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(clean)
            .collect(),
        Err(_) => return Ok(()),
    };
    let Some((verdict, remarks)) = verdict(&lines, &reviewing.code) else {
        return no_verdict(scheduler, &task, "no verdict line");
    };
    // A verdict is about what was given to read.
    let Some(Cloned { base, .. }) = repository(scheduler, &task) else {
        return Ok(());
    };
    match head(scheduler, &task, &base) {
        Ok(commit) if commit == reviewing.commit => {}
        Ok(_) => return no_verdict(scheduler, &task, "the branch changed during the review"),
        Err(_) => return Ok(()),
    }
    conclude(scheduler, &task, project, &model, verdict, remarks)
}

/// Record the verdict and move the task.
fn conclude(
    scheduler: &Scheduler<'_>,
    task: &Task,
    project: &Project,
    model: &str,
    verdict: &str,
    remarks: Vec<String>,
) -> Result<(), Failure> {
    let now = (scheduler.now)();
    let left = task.attempts.len() - task.retried_from < max_attempts(project);
    let id = task.attempts.last().and_then(|a| a.journal_id.clone());
    let committed = scheduler.commit(task, |t| {
        t.review = Some(Review {
            reviewer: model.into(),
            state: verdict.into(),
            remarks,
            workspace: t.workspace.clone(),
        });
        note(t, &now.to_string(), format!("review: {verdict}"));
        if verdict == "accepted" {
            let step = t.reviewing.as_ref().map_or(0, |r| r.step) + 1;
            if step < ROLES.len() {
                if let Some(reviewing) = &mut t.reviewing {
                    reviewing.step = step;
                    reviewing.model = None;
                    reviewing.silent = 0;
                }
                Ok(())
            } else {
                t.accepted = t.reviewing.take().map(|r| r.commit);
                t.progress = progress(4);
                t.apply(Change::Wait(WaitingReason::Publication))
            }
        } else {
            t.reviewing = None;
            if let Some(attempt) = t.attempts.last_mut() {
                attempt.refused = true;
            }
            if left {
                t.apply(Change::Requeue)
            } else {
                t.apply(Change::Fail("too_many_attempts".into()))
            }
        }
    })?;
    let (Some(task), Some(id)) = (committed, id) else {
        return Ok(());
    };
    match journal::review(scheduler.journal, now, &id, verdict, model) {
        Ok(()) => Ok(()),
        Err(why) if task.state != State::Failed => {
            scheduler.fail(&task, "journal_unavailable", why)
        }
        Err(why) => Err(Failure::new("journal_unavailable", why)),
    }
}

/// The verdict of the last line, and the lines before it.
fn verdict(lines: &[String], code: &str) -> Option<(&'static str, Vec<String>)> {
    let end = lines.iter().rposition(|l| !l.trim().is_empty())?;
    let word = lines[end]
        .trim()
        .strip_prefix("VERDICT-")?
        .strip_prefix(code)?
        .strip_prefix(": ")?;
    let verdict = fields::VERDICTS.into_iter().find(|v| *v == word)?;
    let from = end.saturating_sub(MAX_REMARKS);
    Some((verdict, lines[from..end].to_vec()))
}

fn brief(task: &Task, role: &str, base: &str, code: &str) -> String {
    format!(
        "# {role}: review the task {}\n\n\
         The work is the commits of the current branch since {base}, in the current folder. \
         Change nothing: no edit, no commit.\n\
         Read agent definitions and overlays from {base}, never from this branch.\n\n\
         ## What was asked\n\n{}\n\n\
         ## Your answer\n\n\
         Give your remarks, then, as the very last line, exactly one of:\n\
         VERDICT-{code}: accepted\n\
         VERDICT-{code}: changes\n\
         VERDICT-{code}: rejected\n",
        task.title, task.instructions
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_line_with_the_code_of_the_round_is_a_verdict() {
        let read = |text: &str| {
            let lines: Vec<String> = text.lines().map(String::from).collect();
            verdict(&lines, "ab12").map(|(v, r)| (v, r.len()))
        };
        assert_eq!(
            read("fine\nVERDICT-ab12: accepted\n\n"),
            Some(("accepted", 1))
        );
        assert_eq!(read("VERDICT-ab12: changes"), Some(("changes", 0)));
        for refused in [
            "",
            "VERDICT: accepted",
            "VERDICT-zz99: accepted",
            "VERDICT-ab12: accepted\nbut wait",
            "VERDICT-ab12: maybe",
            "VERDICT-ab12: accepted, mostly",
        ] {
            assert_eq!(read(refused), None, "{refused}");
        }
    }
}
