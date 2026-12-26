//! What two readings of an environment say happened between them, what is kept of it, and the
//! notifications about what has ended.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use spillway_ui_data::{
    notices, observe, observe_orchestrator, set_notices_read, Ended, EndedRun, EndedTask, Event,
    Fact, Kind, Seen, SeenOrchestrator, Snapshot, Store, Tone,
};

const T0: &str = "2026-12-23T08:00:00Z";
const T1: &str = "2026-12-23T09:00:00Z";

fn workspace(slug: &str, state: &str) -> Value {
    json!({
        "slug": slug, "project": "demo", "branch": "feat/x", "worktree": "/w", "url": null,
        "state": state, "error": null, "containers": {"running": 1, "total": 1}, "warnings": [],
        "created_at": "2026-12-23T08:30:00Z", "created_by": "operator"
    })
}

fn repository(project: &str) -> Value {
    let fake: Value =
        serde_json::from_str(include_str!("../../spillway/ui/src/data/fake.json")).unwrap();
    let mut one = fake["environments"][0]["repositories"][0].clone();
    one["project"] = json!(project);
    one
}

fn snapshot(change: Value) -> Snapshot {
    let mut value = json!({
        "name": "dev-1", "address": "agent@dev-1", "status": "ok", "reason": null,
        "version": "0.1.0", "last_contact": null, "info": null, "stats": null, "checks": null,
        "repositories": [repository("demo")], "workspaces": [workspace("a", "running")]
    });
    for (key, new) in change.as_object().unwrap() {
        value[key] = new.clone();
    }
    serde_json::from_value(value).unwrap()
}

/// What is said of `after`, read once `before` had been.
fn between(before: Value, after: Value) -> Vec<Value> {
    let (seen, _) = observe(None, true, &snapshot(before), "0.1.0", T0);
    let (_, events) = observe(Some(&seen), true, &snapshot(after), "0.1.0", T1);
    said(&events)
}

fn said(events: &[Event]) -> Vec<Value> {
    events
        .iter()
        .map(|e| serde_json::to_value(e).unwrap())
        .collect()
}

fn event(at: &str, fact: Value) -> Value {
    let mut all = json!({"at": at, "environment": "dev-1"});
    for (key, value) in fact.as_object().unwrap() {
        all[key] = value.clone();
    }
    all
}

#[test]
fn the_first_reading_only_says_that_the_environment_arrived() {
    let (_, events) = observe(None, false, &snapshot(json!({})), "0.1.0", T0);
    assert_eq!(
        said(&events),
        [event(T0, json!({"type": "environment-added"}))]
    );
    let (_, events) = observe(None, true, &snapshot(json!({})), "0.1.0", T0);
    assert_eq!(events, []);
}

#[test]
fn nothing_is_said_when_nothing_changed() {
    assert_eq!(between(json!({}), json!({})), Vec::<Value>::new());
}

#[test]
fn each_change_of_a_workspace_is_said() {
    let a = json!({"slug": "a", "project": "demo", "branch": "feat/x"});
    let with = |more: Value| {
        let mut all = a.clone();
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        all
    };
    let empty = json!({"workspaces": []});
    // Made between the two: dated by the environment, then in its state.
    assert_eq!(
        between(empty.clone(), json!({})),
        [
            event(
                "2026-12-23T08:30:00Z",
                with(json!({"type": "workspace-created", "by": "operator"}))
            ),
            event(
                T1,
                with(json!({"type": "workspace-state", "state": "running", "code": null}))
            ),
        ]
    );
    assert_eq!(
        between(json!({}), empty),
        [event(T1, with(json!({"type": "workspace-removed"})))]
    );
    // The code of the failure, never its message: it may hold the output of a command.
    let mut failed = workspace("a", "failed");
    failed["error"] = json!({"code": "hook_failed", "message": "token=abc"});
    assert_eq!(
        between(json!({}), json!({"workspaces": [failed]})),
        [event(
            T1,
            with(json!({"type": "workspace-state", "state": "failed", "code": "hook_failed"}))
        )]
    );
    let removing = json!({"workspaces": [workspace("a", "removing")]});
    assert_eq!(between(json!({}), removing), Vec::<Value>::new());
    // Same slug, another workspace.
    let mut again = workspace("a", "running");
    again["created_at"] = json!("2026-12-23T08:45:00Z");
    let events = between(json!({}), json!({"workspaces": [again]}));
    assert_eq!(events[0]["type"], "workspace-created");
}

#[test]
fn a_silent_environment_says_only_that_and_the_rest_once_it_is_back() {
    let (seen, _) = observe(None, true, &snapshot(json!({})), "0.1.0", T0);
    // What it shows then is what was remembered, or nothing.
    let silent = snapshot(json!({"status": "stale", "workspaces": null, "repositories": null}));
    let (seen, events) = observe(Some(&seen), true, &silent, "0.1.0", T1);
    let lost = json!({"type": "environment-status", "status": "stale"});
    assert_eq!(said(&events), [event(T1, lost)]);
    let (seen, events) = observe(Some(&seen), true, &silent, "0.1.0", T1);
    assert_eq!(events, []);
    let back = snapshot(json!({"workspaces": []}));
    let (_, events) = observe(Some(&seen), true, &back, "0.1.0", T1);
    let types: Vec<_> = said(&events).iter().map(|e| e["type"].clone()).collect();
    assert_eq!(types, ["environment-status", "workspace-removed"]);
}

#[test]
fn a_list_that_was_not_answered_is_not_an_empty_one() {
    let unknown = json!({"workspaces": null, "repositories": null});
    assert_eq!(between(json!({}), unknown.clone()), Vec::<Value>::new());
    assert_eq!(between(unknown, json!({})), Vec::<Value>::new());
}

#[test]
fn projects_keys_and_versions_are_followed() {
    let two = json!({"repositories": [repository("demo"), repository("other")]});
    assert_eq!(
        between(json!({}), two.clone()),
        [event(
            T1,
            json!({"type": "project-added", "project": "other"})
        )]
    );
    assert_eq!(
        between(two, json!({})),
        [event(
            T1,
            json!({"type": "project-removed", "project": "other"})
        )]
    );
    assert_eq!(
        between(json!({}), json!({"revoked_keys": ["demo"]})),
        [event(T1, json!({"type": "key-revoked", "project": "demo"}))]
    );
    assert_eq!(
        between(json!({"version": "0.0.9"}), json!({})),
        [event(
            T1,
            json!({"type": "environment-updated", "from": "0.0.9", "to": "0.1.0"})
        )]
    );
}

#[test]
fn an_update_to_make_is_said_once_per_version_of_the_client() {
    let old = snapshot(json!({}));
    let read = |seen: Option<&Seen>, client| observe(seen, true, &old, client, T0);
    let (seen, events) = read(None, "0.2.0");
    let behind = |version| {
        [event(
            T0,
            json!({"type": "update-available", "version": version}),
        )]
    };
    assert_eq!(said(&events), behind("0.2.0"));
    let (seen, events) = read(Some(&seen), "0.2.0");
    assert_eq!(events, []);
    // 0.10 is after 0.2.
    let (_, events) = read(Some(&seen), "0.10.0");
    assert_eq!(said(&events), behind("0.10.0"));
}

#[test]
fn hostile_text_is_bounded_and_cannot_reorder_a_line() {
    let mut one = workspace("b", "running");
    one["branch"] = json!(format!("feat\u{202e}\u{1b}[2J\n{}", "x".repeat(500)));
    one["created_at"] = json!("2999-01-01T00:00:00Z");
    let events = between(
        json!({"workspaces": []}),
        json!({"workspaces": [one.clone()]}),
    );
    let branch = events[0]["branch"].as_str().unwrap();
    assert!(branch.starts_with("feat[2Jx") && branch.len() <= 200);
    // A clock that is ahead does not put a line above all others for ever.
    assert_eq!(events[0]["at"], T1);
}

#[test]
fn an_orchestrator_is_followed_from_its_second_reading() {
    let seen = |running, since: &str, projects: &[&str]| SeenOrchestrator {
        running,
        since: Some(since.into()),
        projects: projects
            .iter()
            .map(|p| p.to_string())
            .collect::<BTreeSet<_>>(),
    };
    let first = seen(true, T0, &["demo"]);
    assert_eq!(observe_orchestrator(None, &first, "dev-1", T1), []);
    let types = |after: &SeenOrchestrator| -> Vec<Value> {
        said(&observe_orchestrator(Some(&first), after, "dev-1", T1))
    };
    assert_eq!(
        types(&seen(true, "2026-12-23T08:30:00Z", &["other"])),
        [
            event(
                "2026-12-23T08:30:00Z",
                json!({"type": "orchestrator-started"})
            ),
            event(T1, json!({"type": "project-assigned", "project": "other"})),
            event(T1, json!({"type": "project-released", "project": "demo"})),
        ]
    );
    assert_eq!(
        types(&seen(false, T0, &["demo"])),
        [event(T1, json!({"type": "orchestrator-stopped"}))]
    );
}

#[test]
fn events_are_kept_with_what_the_next_reading_is_compared_with_and_forgotten_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ui.sqlite");
    let mut store = Store::open(&path).unwrap();
    let day = 86_400;
    let one = |fact: Fact| Event {
        at: T0.into(),
        environment: "dev-1".into(),
        fact,
    };
    let old = [one(Fact::EnvironmentAdded)];
    store
        .record("dev-1", Kind::Seen, &1, &old, 100 * day)
        .unwrap();
    // A refused event leaves neither.
    let mut bad = one(Fact::EnvironmentRemoved);
    bad.environment = "../x".into();
    assert!(store
        .record("dev-1", Kind::Seen, &2, &[bad], 100 * day)
        .is_err());
    drop(store);
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.events().unwrap(), old);
    assert_eq!(
        store
            .state::<i32>("dev-1", Kind::Seen)
            .unwrap()
            .unwrap()
            .value,
        1
    );

    let new = [one(Fact::OrchestratorStarted)];
    store.add_events(&new, 191 * day).unwrap();
    assert_eq!(store.events().unwrap(), new);
    let many: Vec<Event> = (0..5100).map(|_| one(Fact::EnvironmentAdded)).collect();
    store.add_events(&many, 191 * day).unwrap();
    assert_eq!(store.events().unwrap().len(), 5000);
}

fn a_run(id: &str, state: &str, finished_at: Option<&str>) -> EndedRun {
    EndedRun {
        environment: "dev-1".into(),
        id: id.into(),
        project: "demo".into(),
        label: "e2e".into(),
        state: state.into(),
        finished_at: finished_at.map(Into::into),
    }
}

fn a_task(id: &str, merged: Option<u64>) -> EndedTask {
    EndedTask {
        orchestrator: "dev-1".into(),
        task: id.into(),
        project: "demo".into(),
        at: "2026-12-23T08:20:00Z".into(),
        title: Some("Add a field".into()),
        merged,
    }
}

#[test]
fn what_ended_since_the_first_reading_is_notified_the_newest_first() {
    let since = BTreeMap::from([("dev-1".to_string(), T0.to_string())]);
    let runs = [
        a_run("r1", "failed", Some("2026-12-23T08:10:00Z")),
        a_run("r2", "timeout", Some("2026-12-23T08:40:00Z")),
        // Before the first reading, stopped by someone, passed, still running.
        a_run("r3", "failed", Some("2026-12-23T07:59:59Z")),
        a_run("r4", "cancelled", Some("2026-12-23T08:41:00Z")),
        a_run("r5", "done", Some("2026-12-23T08:42:00Z")),
        a_run("r6", "running", None),
    ];
    let tasks = [a_task("t1", None), a_task("t2", Some(8))];
    let of = |fact| Event {
        at: T1.into(),
        environment: "dev-1".into(),
        fact,
    };
    let events = [
        of(Fact::UpdateAvailable {
            version: "0.2.0".into(),
        }),
        of(Fact::EnvironmentAdded),
    ];
    let now = "2026-12-23T10:00:00Z".parse().unwrap();
    let all = notices(&runs, &tasks, &events, &since, now);
    let ids: Vec<&str> = all.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "dev-1/behind/0.2.0/2026-12-23T09:00:00Z",
            "dev-1/run/r2/2026-12-23T08:40:00Z",
            "dev-1/task-done/t1/2026-12-23T08:20:00Z",
            "dev-1/task-done/t2/2026-12-23T08:20:00Z",
            "dev-1/run/r1/2026-12-23T08:10:00Z",
        ]
    );
    let tones: Vec<Tone> = all.iter().map(|n| n.severity).collect();
    assert_eq!(
        tones,
        [Tone::Info, Tone::Danger, Tone::Ok, Tone::Ok, Tone::Danger]
    );
    assert!(matches!(
        all[3].what,
        Ended::PullRequestMerged { number: 8, .. }
    ));

    // An environment that was never read has no news, and a month later neither has this one.
    assert_eq!(notices(&runs, &tasks, &events, &BTreeMap::new(), now), []);
    let later = "2027-02-01T00:00:00Z".parse().unwrap();
    assert_eq!(notices(&runs, &tasks, &events, &since, later), []);
}

#[test]
fn a_mark_is_put_on_and_taken_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("ui.sqlite")).unwrap();
    let since = BTreeMap::from([("dev-1".to_string(), T0.to_string())]);
    let now = T1.parse().unwrap();
    let mut all = notices(&[], &[a_task("t1", None)], &[], &since, now);
    let id = all[0].id.clone();
    store.mark_read(&[&id], 1).unwrap();
    set_notices_read(&mut all, &store).unwrap();
    assert!(all[0].read);
    store.mark_unread(&[&id]).unwrap();
    set_notices_read(&mut all, &store).unwrap();
    assert!(!all[0].read);
}
