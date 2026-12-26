//! `project.stop` and `project.start`: one project stops, the others go on.

use super::*;

impl World {
    /// `other`, on the same environments as `demo`.
    fn with_other(self) -> Self {
        let mut projects = self.store.projects().unwrap();
        projects.insert("other".into(), projects["demo"].clone());
        self.store.save_projects(&projects).unwrap();
        self
    }

    fn stop(&self, stop_tasks: bool) -> Result<Value, Failure> {
        let args = json!({"project": "demo", "stop_tasks": stop_tasks});
        self.request("project.stop", args)
    }

    fn start(&self) {
        self.request("project.start", json!({"project": "demo"}))
            .unwrap();
    }

    fn stopped(&self) -> Option<String> {
        self.store.projects().unwrap()["demo"].stopped_at.clone()
    }
}

#[test]
fn a_stopped_project_gives_out_nothing_while_another_goes_on() {
    let w = World::new().with_other();
    w.fake.change("one", |m| m.ungrouped = true);
    let mine = w.add(1, 1);
    let mut theirs = w.task(&w.add(2, 1));
    theirs.project = "other".into();
    w.store.save_task(&theirs).unwrap();
    assert_eq!(w.stop(false).unwrap()["tasks"], json!([]));

    w.tick();
    w.later(600);
    w.tick();
    assert_eq!(state(&w.task(&mine)), (State::Waiting, None));
    // Looked at, unlike the first: no environment has its repository here.
    assert_eq!(
        w.task(&theirs.id).waiting_reason,
        Some(WaitingReason::NoEnvironment)
    );

    w.start();
    w.tick();
    assert_eq!(w.task(&mine).state, State::Running);
}

#[test]
fn tasks_at_work_are_only_stopped_when_asked() {
    let w = World::new();
    let (running, waiting) = (w.add(1, 1), w.add(2, 2));
    w.tick();
    let refused = w.stop(false).unwrap_err();
    assert_eq!(refused.code, "tasks_running");
    assert_eq!(refused.details["tasks"], json!([running]));
    assert_eq!(w.stopped(), None);
    assert_eq!(w.task(&running).state, State::Running);

    let before = w.task(&waiting);
    assert_eq!(w.stop(true).unwrap()["tasks"], json!([running]));
    assert_eq!(w.fake.called("agent.stop").len(), 1);
    let task = w.task(&running);
    assert_eq!(task.state, State::Waiting);
    assert_eq!(task.attempts[0].outcome.as_deref(), Some("error"));
    assert_eq!(w.task(&waiting), before, "not at work: left as it was");
    let Event::Finish(_) = w.events().pop().unwrap() else {
        panic!("the attempt is closed in the journal");
    };

    // It goes on where its work is.
    w.start();
    w.tick();
    let task = w.task(&running);
    assert_eq!((task.state, task.attempts.len()), (State::Running, 2));
    assert_eq!(w.fake.called("workspace.up")[1].0, "one");
}

#[test]
fn a_reviewer_at_work_is_stopped_too() {
    let w = World::new();
    let id = w.reviewed();
    w.tick();
    assert!(w.task(&id).reviewing.unwrap().model.is_some());
    assert_eq!(w.stop(false).unwrap_err().code, "tasks_running");
    w.stop(true).unwrap();
    assert_eq!(w.fake.called("agent.stop").len(), 1);
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Review, Some(WaitingReason::Reviewer)));
    assert_eq!(task.review.unwrap().state, "no_verdict");
    let sessions = w.fake.called("agent.start").len();
    w.later(600);
    w.tick();
    assert_eq!(w.fake.called("agent.start").len(), sessions);
    w.start();
    w.tick();
    assert_eq!(w.fake.called("agent.start").len(), sessions + 1);
}

#[test]
fn a_session_that_cannot_be_stopped_keeps_the_project_going() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    w.fake.change("one", |m| m.down = true);
    assert_eq!(w.stop(true).unwrap_err().code, "runtime_error");
    assert_eq!(w.stopped(), None);
    assert_eq!(w.task(&id).state, State::Running);
}

#[test]
fn a_task_that_was_being_started_does_not_start_and_keeps_its_workspace() {
    let w = World::new();
    let id = w.add(1, 1);
    *w.fake.stop_during.lock().unwrap() = Some((w.store.root.clone(), "workspace.up"));
    w.tick();
    assert!(w.fake.called("agent.start").is_empty());
    let task = w.task(&id);
    assert_eq!((task.state, task.attempts.len()), (State::Waiting, 0));
    assert_eq!(task.environment, "one");
    assert!(task.workspace.is_some());
    // The attempt written before is closed.
    assert!(matches!(w.events().pop(), Some(Event::Finish(_))));
}

#[test]
fn stopping_and_starting_twice_change_nothing_more() {
    let w = World::new();
    w.stop(false).unwrap();
    let since = w.stopped();
    assert!(since.is_some());
    w.later(60);
    assert_eq!(w.stop(false).unwrap()["stopped_at"], json!(since));
    w.start();
    w.start();
    assert_eq!(w.stopped(), None);
}

#[test]
fn a_move_that_fails_gives_a_stopped_project_back_stopped() {
    let w = World::new();
    w.stop(false).unwrap();
    w.request("project.export", json!({"project": "demo"}))
        .unwrap();
    // Being moved: neither command has a hold on it.
    assert_eq!(w.stop(false).unwrap_err().code, "project_not_assigned");
    let args = json!({"project": "demo", "environments": ["one"]});
    w.request("project.assign", args).unwrap();
    assert!(w.stopped().is_some());
}
