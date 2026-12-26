//! Approvals of the top level where the operator account gives them. The account of the tests
//! plays it: its `/` is the folder of the world.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

use spillway_common::operator::{OperatorStore, OPERATOR_DIR};
use spillway_common::request::{Actor, Request};

use super::*;
use crate::activation::Switches;
use crate::approval;

const REPO: &str = "acme/demo-site";

fn store(w: &World) -> OperatorStore {
    let owner = fs::metadata(w.dir.path()).unwrap().uid();
    OperatorStore::new(w.dir.path(), owner)
}

fn remote() -> World {
    let mut w = World::new();
    let folder = w.dir.path().join(OPERATOR_DIR);
    fs::create_dir_all(&folder).unwrap();
    for folder in [&folder, folder.parent().unwrap()] {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
    }
    w.store.switches = Switches::Operator(Ok(store(&w)));
    w
}

/// Under the operator account.
fn approve(w: &World, task: &str, repo: &str, level: u32) {
    let args = json!({"task": task, "repo": repo, "level": level, "by": "Jane Doe"});
    let request = Request {
        command: "task.approve".into(),
        actor: Actor::Operator,
        args: args.as_object().unwrap().clone(),
    };
    approval::give(&store(w), &request, w.clock.get()).unwrap();
}

fn look(w: &World) {
    w.later(RETRY_SECONDS + 1);
    w.tick();
}

fn waits(w: &World, id: &str) -> bool {
    state(&w.task(id)) == (State::Waiting, Some(WaitingReason::Approval))
}

#[test]
fn only_what_the_operator_account_approved_counts() {
    let w = remote();
    let id = w.add(1, 2);
    w.tick();
    assert!(waits(&w, &id));
    let args = json!({"task": id, "level": 2, "by": "Jane Doe"});
    let refused = w.request("task.approve", args).unwrap_err();
    assert_eq!(refused.code, "not_permitted");
    // The journal and the state changed by hand.
    let now = w.clock.get();
    let forged = journal::approve(&w.journal(), now, &id, REPO, 2, "Jane Doe", None).unwrap();
    let mut task = w.task(&id);
    task.approval = Some(forged);
    w.store.save_task(&task).unwrap();
    look(&w);
    assert!(waits(&w, &id));
    // Another repository, another task, a lower level.
    approve(&w, &id, "acme/other", 2);
    approve(&w, "T9", REPO, 2);
    approve(&w, &id, REPO, 1);
    look(&w);
    assert!(waits(&w, &id));
    approve(&w, &id, REPO, 2);
    look(&w);
    assert_eq!(w.task(&id).model.as_deref(), Some("acme/top@1"));
}

#[test]
fn an_approval_serves_every_attempt_and_is_in_the_journal_once() {
    let w = remote();
    let id = w.add(1, 2);
    approve(&w, &id, REPO, 2);
    w.tick();
    w.request("task.stop", json!({ "task": id })).unwrap();
    w.request("task.retry", json!({ "task": id })).unwrap();
    look(&w);
    assert_eq!(w.task(&id).attempts.len(), 2);
    let events = w.events();
    let approvals: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Approve(a) => Some(a.id.as_str()),
            _ => None,
        })
        .collect();
    let named: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Start(s) => s.approval.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(approvals.len(), 1);
    assert_eq!(named, [approvals[0]; 2]);
}

#[test]
fn a_folder_that_cannot_be_trusted_approves_nothing_and_the_task_says_why() {
    let w = remote();
    let (top, low) = (w.add(1, 2), w.add(2, 1));
    approve(&w, &top, REPO, 2);
    let folder = w.dir.path().join(OPERATOR_DIR);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
    w.tick();
    assert!(waits(&w, &top));
    let said = &w.task(&top).log.last().unwrap().message.clone();
    assert!(said.contains("can be written by another account"), "{said}");
    // A task that needs no approval goes on.
    assert_eq!(w.task(&low).state, State::Running);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    look(&w);
    assert_eq!(w.task(&top).state, State::Running);
}

#[test]
fn an_approval_from_before_the_project_came_does_not_count() {
    let w = remote();
    let id = w.add(1, 2);
    approve(&w, &id, REPO, 2);
    let mut projects = w.store.projects().unwrap();
    projects.get_mut("demo").unwrap().assigned_at = "2026-12-23T10:00:01Z".into();
    w.store.save_projects(&projects).unwrap();
    w.tick();
    assert!(waits(&w, &id));
}
