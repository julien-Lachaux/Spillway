//! What needs attention, its notification ids across computations and restarts, and the
//! grouping of projects.

use serde_json::{json, Value};
use spillway_ui_data::{
    attention, projects, set_read, Onsets, Severity, Snapshot, Store, Thresholds, Tracked,
};

fn info(workspaces_limit: u32) -> Value {
    json!({
        "name": "a", "kind": "remote", "roles": ["dev"], "runner": null, "os": null,
        "engine": null, "version": "0.1.0", "domain": "dev.example.com", "url_scheme": "https",
        "limits": {"max_workspaces": workspaces_limit, "ceiling": null, "max_runs": null,
                   "runs_ceiling": null, "editable": true},
        "usage": {"workspaces": 1}, "auto_update": null, "update": null, "operator_set": true,
        "warnings": [],
    })
}

fn workspace(state: &str) -> Value {
    json!({
        "slug": "demo-fix", "project": "grp/demo", "branch": "fix", "worktree": "/w",
        "url": null, "state": state, "error": null,
        "containers": {"running": 0, "total": 0}, "warnings": [],
        "created_at": "2026-12-20T09:00:00Z", "created_by": "operator",
    })
}

fn environment(name: &str, status: &str, state: &str) -> Snapshot {
    serde_json::from_value(json!({
        "name": name, "address": null, "status": status, "reason": null, "version": null,
        "last_contact": null, "info": info(4), "stats": {"cpu_percent": 100.0, "cpus": 2,
        "mem_used_bytes": 1, "mem_total_bytes": 10, "sampled_at": "2026-12-23T08:00:00Z"},
        "checks": null, "repositories": null, "workspaces": [workspace(state)],
    }))
    .unwrap()
}

fn ids(environments: &[Snapshot], onsets: &mut Onsets, now: &str) -> Vec<String> {
    attention(environments, &[], Thresholds::default(), onsets, now)
        .into_iter()
        .map(|i| i.id)
        .collect()
}

#[test]
fn an_id_stays_while_the_condition_holds_and_changes_when_it_comes_back() {
    let mut onsets = Onsets::new();
    let first = ids(&[environment("a", "ok", "failed")], &mut onsets, "t1");
    assert_eq!(first, ["a/cpu/-/t1", "a/workspace-failed/demo-fix/t1"]);
    let again = ids(&[environment("a", "ok", "failed")], &mut onsets, "t2");
    assert_eq!(again, first);

    // Silent: only its status, and nothing of what it had raised is lost.
    let silent = ids(&[environment("a", "stale", "failed")], &mut onsets, "t3");
    assert_eq!(silent, ["a/status/-/t3"]);
    let back = ids(&[environment("a", "ok", "failed")], &mut onsets, "t4");
    assert_eq!(back, first);

    // The outage is over, then another starts.
    assert_eq!(
        ids(&[environment("a", "stale", "failed")], &mut onsets, "t5"),
        ["a/status/-/t5"]
    );

    // Ended, then back: a new occurrence.
    ids(&[environment("a", "ok", "running")], &mut onsets, "t6");
    let new = ids(&[environment("a", "ok", "failed")], &mut onsets, "t7");
    assert!(
        new.contains(&"a/workspace-failed/demo-fix/t7".to_string()),
        "{new:?}"
    );

    // An environment that left the list is forgotten.
    ids(&[], &mut onsets, "t8");
    assert!(onsets.is_empty());
}

#[test]
fn the_most_severe_comes_first_and_old_data_raises_only_the_status() {
    let mut full = environment("a", "ok", "running");
    full.info = serde_json::from_value(info(1)).unwrap();
    let silent = environment("b", "stale", "failed");
    let thresholds = Thresholds {
        cpu: 101,
        memory: 5,
    };
    let found = attention(&[full, silent], &[], thresholds, &mut Onsets::new(), "t");
    let kinds: Vec<_> = found
        .iter()
        .map(|i| serde_json::to_value(i).unwrap())
        .map(|v| format!("{} {} {}", v["environment"], v["type"], v["severity"]))
        .collect();
    assert_eq!(
        kinds,
        [
            r#""b" "status" "danger""#,
            r#""a" "limit" "warning""#,
            r#""a" "memory" "warning""#,
        ]
    );
}

#[test]
fn a_failed_check_comes_with_the_failures_before_the_warnings() {
    let mut one = environment("a", "ok", "running");
    one.info = serde_json::from_value(info(1)).unwrap();
    one.stats = None;
    one.checks = serde_json::from_value(json!([
        {"id": "engine", "ok": true, "message": "m"},
        {"id": "identity", "ok": false, "message": "m"},
    ]))
    .unwrap();
    let found = attention(&[one], &[], Thresholds::default(), &mut Onsets::new(), "t");
    let raised: Vec<_> = found.iter().map(|i| (i.id.as_str(), i.severity)).collect();
    assert_eq!(
        raised,
        [
            ("a/check/identity/t", Severity::Danger),
            ("a/limit/-/t", Severity::Warning),
        ]
    );
}

#[test]
fn hostile_text_does_not_make_an_identifier_the_store_refuses() {
    let mut one = environment("a", "ok", "running");
    let mut value = info(4);
    value["warnings"] = json!([{"code": format!("x/\n{}", "y".repeat(500)), "message": "m"}]);
    one.info = serde_json::from_value(value).unwrap();
    let found = ids(&[one], &mut Onsets::new(), "2026-12-23T08:00:00.000000000Z");
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("s/ui.sqlite")).unwrap();
    let ids: Vec<&str> = found.iter().map(String::as_str).collect();
    store.mark_read(&ids, 0).unwrap();
}

#[test]
fn wide_characters_do_not_make_an_identifier_the_store_refuses() {
    let mut one = environment("a", "ok", "running");
    let mut value = info(4);
    value["warnings"] = json!([{"code": "\u{1d538}".repeat(64), "message": "m"}]);
    one.info = serde_json::from_value(value).unwrap();
    one.name = None;
    one.address = Some("\u{1d539}".repeat(200));
    let found = ids(&[one], &mut Onsets::new(), "2026-12-23T08:00:00.000000000Z");
    assert!(!found.is_empty());
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("s/ui.sqlite")).unwrap();
    let ids: Vec<&str> = found.iter().map(String::as_str).collect();
    store.mark_read(&ids, 0).unwrap();
}

#[test]
fn an_unanswered_measure_or_check_keeps_the_occurrence() {
    let failing = || {
        let mut one = environment("a", "ok", "running");
        one.checks =
            serde_json::from_value(json!([{"id": "engine", "ok": false, "message": "m"}])).unwrap();
        one.stats = serde_json::from_value(json!({
            "cpu_percent": 99.0, "cpus": 4, "mem_used_bytes": 99, "mem_total_bytes": 100,
            "sampled_at": "2026-12-23T08:00:00Z",
        }))
        .unwrap();
        one
    };
    let mut onsets = Onsets::new();
    let first = ids(&[failing()], &mut onsets, "t1");
    let mut unanswered = failing();
    unanswered.checks = None;
    unanswered.stats = None;
    ids(&[unanswered], &mut onsets, "t2");
    assert_eq!(ids(&[failing()], &mut onsets, "t3"), first);
}

#[test]
fn another_command_to_approve_is_another_notification() {
    let mut one = environment("a", "ok", "running");
    let waiting = |prints: &[&str]| {
        let all: Vec<Value> = prints
            .iter()
            .map(|p| {
                json!({"project": "demo", "command": "workspace.up", "workspaces": [],
                       "fingerprint": p})
            })
            .collect();
        serde_json::from_value(json!(all)).unwrap()
    };
    let mut onsets = Onsets::new();
    let mut of = |approvals, now: &str| {
        one.approvals = approvals;
        let all = ids(std::slice::from_ref(&one), &mut onsets, now);
        all.into_iter()
            .find(|i| i.starts_with("a/commands/"))
            .map(|i| i.split('/').skip(2).map(String::from).collect::<Vec<_>>())
    };
    assert_eq!(of(Some(waiting(&[])), "t0"), None);
    let first = of(Some(waiting(&["x", "y"])), "t1").unwrap();
    // The same ones, in another order, and after a reading that did not say.
    assert_eq!(of(None, "t2"), None);
    assert_eq!(of(Some(waiting(&["y", "x"])), "t3").unwrap(), first);
    let other = of(Some(waiting(&["x", "z"])), "t4").unwrap();
    assert_ne!(other[0], first[0]);
    // The same content in another project is another approval.
    let mut elsewhere: Vec<spillway_ui_data::Unapproved> = waiting(&["x", "z"]);
    elsewhere[0].project = "other".into();
    assert_ne!(of(Some(elsewhere), "t5").unwrap()[0], other[0]);
}

#[test]
fn onsets_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s/ui.sqlite");
    let mut onsets = Onsets::new();
    let first = ids(&[environment("a", "ok", "failed")], &mut onsets, "t1");
    Store::open(&path).unwrap().save_onsets(&onsets).unwrap();
    let mut read = Store::open(&path).unwrap().onsets().unwrap();
    assert_eq!(read, onsets);
    let again = ids(&[environment("a", "ok", "failed")], &mut read, "t2");
    assert_eq!(again, first);
}

#[test]
fn a_project_gathers_its_clones_and_workspaces_across_environments() {
    let mut one = environment("a", "ok", "running");
    one.repositories = serde_json::from_value(json!([{
        "project": "grp/demo", "forge": "github.com", "dir": "/d", "remote": "github/acme/demo",
        "default_branch": "main", "key": {"fingerprint": null}, "has_up_command": true,
        "min_version": null, "last_fetch": null,
    }]))
    .unwrap();
    let two = environment("b", "stale", "running");
    let mut unnamed = environment("c", "ok", "running");
    unnamed.name = None;
    let all = projects(&[one, two, unnamed]);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].group.as_deref(), Some("grp"));
    assert_eq!(all[0].clones.len(), 1);
    let on: Vec<_> = all[0].workspaces.iter().map(|w| &w.environment).collect();
    assert_eq!(on, ["a", "b"]);
}

#[test]
fn a_task_that_waits_for_the_operator_is_raised_by_its_orchestrator() {
    let task = |orchestrator: &str, id: &str, state: &str, reason: Option<&str>| {
        serde_json::from_value::<Tracked>(json!({"orchestrator": orchestrator, "task": {
            "id": id, "title": "t", "state": state, "waiting_reason": reason, "error": null,
        }}))
        .unwrap()
    };
    let tasks = [
        task("a", "1", "failed", None),
        task("a", "2", "waiting", Some("approval")),
        task("a", "3", "waiting", Some("limit")),
        task("a", "4", "review", None),
        task("a", "5", "running", None),
        task("b", "6", "failed", None),
    ];
    let mut quiet = environment("a", "ok", "running");
    quiet.stats = None;
    let silent = environment("b", "stale", "running");
    let found = attention(
        &[quiet, silent],
        &tasks,
        Thresholds::default(),
        &mut Onsets::new(),
        "t",
    );
    let ids: Vec<_> = found.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "a/task-failed/1/t",
            "b/status/-/t",
            "a/task-approval/2/t",
            "a/task-review/4/t",
        ]
    );
}

#[test]
fn a_reviewed_task_is_to_publish_then_to_decide_only_if_its_pull_request_is_closed() {
    let raised = |pull_request: Value| {
        let tracked: Tracked = serde_json::from_value(json!({"orchestrator": "a", "task": {
            "id": "1", "title": "t", "project": "demo", "state": "review",
            "waiting_reason": "publication", "error": null, "pull_request": pull_request,
        }}))
        .unwrap();
        let mut quiet = environment("a", "ok", "running");
        quiet.stats = None;
        let mut onsets = Onsets::new();
        let found = attention(
            &[quiet],
            &[tracked],
            Thresholds::default(),
            &mut onsets,
            "t",
        );
        found
            .into_iter()
            .map(|i| serde_json::to_value(i).unwrap())
            .collect::<Vec<_>>()
    };
    let publish = &raised(Value::Null)[0];
    assert_eq!(
        (&publish["type"], &publish["project"]),
        (&json!("task-publish"), &json!("demo"))
    );
    let with = |state: &str| raised(json!({"number": 7, "title": "t", "state": state}));
    assert!(with("open").is_empty());
    let decide = &with("closed")[0];
    assert_eq!(
        (&decide["type"], &decide["number"]),
        (&json!("task-decide"), &json!(7))
    );
}

#[test]
fn a_read_mark_stays_with_its_occurrence_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("s/ui.sqlite")).unwrap();
    let raise = |store: &Store, onsets: &mut Onsets, state: &str, now: &str| {
        let environments = [environment("a", "ok", state)];
        let mut found = attention(&environments, &[], Thresholds::default(), onsets, now);
        set_read(&mut found, store).unwrap();
        found
            .into_iter()
            .filter(|i| i.id.starts_with("a/workspace-failed/"))
            .collect::<Vec<_>>()
    };
    let mut onsets = Onsets::new();
    let first = raise(&store, &mut onsets, "failed", "t1");
    assert!(!first[0].read);
    store.mark_read(&[&first[0].id], 0).unwrap();
    assert!(raise(&store, &mut onsets, "failed", "t2")[0].read);
    raise(&store, &mut onsets, "running", "t3");
    assert!(!raise(&store, &mut onsets, "failed", "t4")[0].read);
}
