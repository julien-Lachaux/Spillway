//! The workspace starts again on the accepted work, before the operator tries it.

use super::*;

/// A task that its two reviewers accepted, `answer` being what the environment then says to `up`.
fn accepted(w: &World, answer: Option<ErrorCode>) -> Task {
    w.fake.change("one", |m| m.commit = "a".into());
    let id = w.reviewed();
    w.review(&id, "accepted");
    w.tick();
    // Not while a session may still use the worktree.
    assert_eq!(w.fake.called("workspace.up").len(), 1);
    if let Some(code) = answer {
        w.fake.change("one", |m| {
            m.refuse.insert("workspace.up", code);
        });
    }
    w.review(&id, "accepted");
    w.task(&id)
}

const PUBLISHABLE: (State, Option<WaitingReason>) =
    (State::Review, Some(WaitingReason::Publication));

#[test]
fn an_accepted_work_is_started_again_once_before_its_publication() {
    let w = World::new();
    let task = accepted(&w, None);
    assert_eq!(state(&task), PUBLISHABLE);
    assert_eq!(task.accepted.as_deref(), Some("a"));
    let up = w.fake.called("workspace.up");
    assert_eq!(up.len(), 2);
    assert_eq!(
        up[1],
        (
            "one".into(),
            json!({"repo": "group/demo", "branch": task.branch})
        )
    );
    w.tick();
    assert_eq!(w.fake.called("workspace.up").len(), 2);
}

#[test]
fn a_workspace_that_does_not_start_again_is_said_and_keeps_the_work() {
    for code in [ErrorCode::CommandNotApproved, ErrorCode::HookFailed] {
        let w = World::new();
        let task = accepted(&w, Some(code));
        assert_eq!(state(&task), PUBLISHABLE, "{code}");
        assert_eq!(task.accepted.as_deref(), Some("a"));
        let said = &task.log.last().unwrap().message;
        assert!(said.contains("did not start again"), "{said}");
        assert!(said.contains(&code.to_string()), "{said}");
        assert_eq!(task.attempts.len(), 1);
    }
}

#[test]
fn a_busy_or_silent_environment_is_asked_again() {
    for silent in [false, true] {
        let w = World::new();
        let id = accepted(&w, Some(ErrorCode::Busy)).id;
        let waits = (State::Review, Some(WaitingReason::Reviewer));
        assert_eq!(state(&w.task(&id)), waits);
        w.fake.change("one", |m| {
            m.refuse.clear();
            m.down = silent;
        });
        w.later(RETRY_SECONDS + 1);
        w.tick();
        if silent {
            assert_eq!(state(&w.task(&id)), waits);
            w.fake.change("one", |m| m.down = false);
            w.later(RETRY_SECONDS + 1);
            w.tick();
        }
        assert_eq!(state(&w.task(&id)), PUBLISHABLE);
        assert_eq!(w.task(&id).accepted.as_deref(), Some("a"));
    }
}

#[test]
fn a_work_without_reviewers_is_started_again_too() {
    let w = World::new();
    w.fake.change("one", |m| {
        m.commit = "a".into();
        m.definition = Some(
            "languages = []\n[agents]\nreview-code = { enabled = false }\n\
             review-security = { enabled = false }\n"
                .into(),
        );
    });
    let id = w.reviewed();
    w.tick();
    w.tick();
    assert_eq!(state(&w.task(&id)), PUBLISHABLE);
    assert_eq!(w.task(&id).accepted.as_deref(), Some("a"));
    assert_eq!(w.fake.called("workspace.up").len(), 2);
}

#[test]
fn a_project_stopped_meanwhile_starts_the_workspace_again_later() {
    let w = World::new();
    w.fake.change("one", |m| m.commit = "a".into());
    let id = w.reviewed();
    w.review(&id, "accepted");
    w.tick();
    *w.fake.stop_during.lock().unwrap() = Some((w.store.root.clone(), "workspace.up"));
    w.review(&id, "accepted");
    assert_eq!(w.task(&id).reviewing.unwrap().step, 2);
    w.request("project.start", json!({"project": "demo"}))
        .unwrap();
    w.tick();
    assert_eq!(state(&w.task(&id)), PUBLISHABLE);
}
