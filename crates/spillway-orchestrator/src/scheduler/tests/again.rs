//! `task.review`: a branch that changed after its review is tested, then reviewed again.

use super::*;

/// A task whose work was accepted at the commit `a`.
fn accepted(w: &World) -> String {
    w.fake.change("one", |m| {
        m.commit = "a".into();
        m.tests = Some("passed");
    });
    let id = w.reviewed();
    w.review(&id, "accepted");
    w.tick();
    w.review(&id, "accepted");
    assert_eq!(w.task(&id).accepted.as_deref(), Some("a"));
    id
}

fn ends(w: &World) -> usize {
    let events = w.events();
    events
        .iter()
        .filter(|e| matches!(e, Event::Finish(_)))
        .count()
}

#[test]
fn a_branch_that_changed_is_tested_then_reviewed_again_in_the_same_attempt() {
    let w = World::new();
    let id = accepted(&w);
    w.fake.change("one", |m| m.commit = "b".into());
    w.request("task.review", json!({"task": id})).unwrap();
    let task = w.task(&id);
    assert_eq!(
        (state(&task), task.accepted),
        ((State::Running, None), None)
    );

    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Review, Some(WaitingReason::Reviewer)));
    assert_eq!(task.tested.as_deref(), Some("b"));
    w.tick();
    w.review(&id, "accepted");
    w.tick();
    w.review(&id, "accepted");
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Review, Some(WaitingReason::Publication))
    );
    assert_eq!(task.accepted.as_deref(), Some("b"));
    assert_eq!((task.attempts.len(), ends(&w)), (1, 1));
}

#[test]
fn tests_that_fail_the_second_time_give_the_work_back_to_an_agent() {
    let w = World::new();
    let id = accepted(&w);
    w.fake.change("one", |m| m.tests = Some("red"));
    w.request("task.review", json!({"task": id})).unwrap();
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Waiting, None));
    assert_eq!(task.attempts[0].tests.as_deref(), Some("red"));
    w.tick();
    assert_eq!(w.task(&id).attempts.len(), 2);
    assert_eq!(ends(&w), 1);
}

#[test]
fn only_a_task_that_waits_for_publication_is_reviewed_again() {
    let w = World::new();
    let early = w.reviewed();
    let again = |id: &str| w.request("task.review", json!({"task": id}));
    assert_eq!(again(&early).unwrap_err().code, "invalid_state");
    w.review(&early, "accepted");
    w.tick();
    w.review(&early, "accepted");
    // Nothing changes while the environment is silent.
    let before = w.task(&early);
    w.fake.change("one", |m| m.down = true);
    assert!(again(&early).is_err());
    assert_eq!(w.task(&early), before);
    w.fake.change("one", |m| m.down = false);
    let publication = json!({"task": early, "number": 7, "title": "t"});
    w.request("task.publication", publication).unwrap();
    assert_eq!(again(&early).unwrap_err().code, "invalid_state");
}
