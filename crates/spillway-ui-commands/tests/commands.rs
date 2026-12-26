//! The commands over a made-up fleet: what reaches an environment, and what the view gets back.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode, VersionInfo};
use spillway_ui_commands::{App, Fleet, Member, Problem, Program, COMMANDS, SHELL_COMMANDS};

const FAKE: &str = include_str!("../../spillway/ui/src/data/fake.json");

#[derive(Default)]
struct World {
    /// `environment` -> `command` -> the data answered.
    answers: HashMap<(String, String), Value>,
    silent: HashSet<String>,
    incompatible: HashSet<String>,
    /// Orchestrators that do not answer while their environment does.
    no_orchestrator: HashSet<String>,
    refused: HashMap<String, ErrorCode>,
    /// Every command sent: `environment command args`.
    sent: Vec<(String, String, Value)>,
    opened: Vec<String>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<World>>);

impl Fake {
    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.0.lock().unwrap()
    }

    fn answer(&self, environment: &str, command: &str, data: Value) {
        let key = (environment.into(), command.into());
        self.world().answers.insert(key, data);
    }

    fn silence(&self, environment: &str) {
        self.world().silent.insert(environment.into());
    }

    fn sent(&self, command: &str) -> Vec<(String, Value)> {
        let world = self.world();
        let of = world.sent.iter().filter(|(_, c, _)| c == command);
        of.map(|(e, _, a)| (e.clone(), a.clone())).collect()
    }
}

impl Fleet for Fake {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.world().opened.push(url.into());
        Ok(())
    }

    fn members(&self) -> Result<Vec<Member>, String> {
        let named = |name: &str, address: Option<&str>| Member {
            name: Some(name.into()),
            address: address.map(String::from),
            fingerprint: address.map(|a| format!("SHA256:{a}")),
        };
        Ok(vec![
            named("local", None),
            named("dev-1", Some("agent@dev-1")),
            Member {
                name: None,
                address: Some("agent@bare".into()),
                fingerprint: None,
            },
        ])
    }

    fn version(&self, environment: &str, program: Program) -> Result<VersionInfo, Problem> {
        let world = self.world();
        if world.silent.contains(environment) {
            return Err(Problem::Unreachable("no route".into()));
        }
        if world.incompatible.contains(environment) {
            return Err(Problem::Incompatible("incompatible: update".into()));
        }
        if program == Program::Orchestrator && world.no_orchestrator.contains(environment) {
            return Err(Problem::Unreachable("not running".into()));
        }
        Ok(VersionInfo::current())
    }

    fn call(
        &self,
        environment: &str,
        _: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Problem> {
        let mut world = self.world();
        world
            .sent
            .push((environment.into(), command.into(), Value::Object(args)));
        if world.silent.contains(environment) {
            return Err(Problem::Unreachable("no route".into()));
        }
        if let Some(code) = world.refused.get(command) {
            return Err(Problem::Refused(ContractError::new(
                *code,
                "refused\u{1b}[2J",
            )));
        }
        world
            .answers
            .get(&(environment.into(), command.into()))
            .cloned()
            .ok_or_else(|| {
                let code = ErrorCode::UnknownCommand;
                Problem::Refused(ContractError::new(code, "unknown command"))
            })
    }
}

/// The first environment of the view's fake data that answers with workspaces.
fn sample() -> Value {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    fake["environments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["status"] == "ok" && e["workspaces"][0].is_object())
        .unwrap()
        .clone()
}

fn a_task(state: &str, waiting_reason: Value) -> Value {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let mut task = fake["tasks"][0]["task"].clone();
    task["id"] = json!("t1");
    task["level"] = json!(3);
    task["state"] = json!(state);
    task["waiting_reason"] = waiting_reason;
    task
}

struct Setup {
    fleet: Fake,
    app: App<Fake>,
    folder: tempfile::TempDir,
}

fn setup() -> Setup {
    let fleet = Fake::default();
    let mut sample = sample();
    sample["info"]["roles"] = json!(["dev", "orchestrator"]);
    for name in ["local", "dev-1"] {
        fleet.answer(name, "environment.info", sample["info"].clone());
        let workspaces = json!({"workspaces": sample["workspaces"]});
        fleet.answer(name, "workspace.list", workspaces);
        fleet.answer(name, "environment.stats", sample["stats"].clone());
        fleet.answer(name, "environment.check", json!({"checks": []}));
        fleet.answer(name, "repo.list", json!({"repositories": []}));
        fleet.answer(name, "task.list", json!({"tasks": []}));
        fleet.answer(name, "workspace.down", json!({}));
    }
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("state/ui.sqlite");
    let app = App::new(fleet.clone(), &database, folder.path()).unwrap();
    Setup { fleet, app, folder }
}

impl Setup {
    fn run(&self, command: &str, args: Value) -> Value {
        self.app.dispatch(command, args).unwrap()
    }

    fn code(&self, command: &str, args: Value) -> String {
        self.app.dispatch(command, args).unwrap_err().code
    }

    /// The same application after a restart: nothing left in memory.
    fn restart(&mut self) {
        let database = self.folder.path().join("state/ui.sqlite");
        self.app = App::new(self.fleet.clone(), &database, self.folder.path()).unwrap();
    }
}

fn actions() -> Vec<(&'static str, Value)> {
    let task = json!({"orchestrator": "dev-1", "task": "t1"});
    vec![
        (
            "key_check",
            json!({"environment": "dev-1", "project": "demo"}),
        ),
        (
            "workspace_down",
            json!({"environment": "dev-1", "slug": "a"}),
        ),
        ("check_environment", json!({"environment": "dev-1"})),
        (
            "environment_limit",
            json!({"environment": "dev-1", "key": "max_workspaces", "value": 3}),
        ),
        (
            "workspace_up",
            json!({"environment": "dev-1", "project": "demo", "branch": "x"}),
        ),
        (
            "workspace_open",
            json!({"environment": "dev-1", "slug": "a"}),
        ),
        (
            "worktree_remove",
            json!({"environment": "dev-1", "path": "/w"}),
        ),
        (
            "route_remove",
            json!({"environment": "dev-1", "address": "a.example.com"}),
        ),
        (
            "route_probe",
            json!({"environment": "dev-1", "host": "a.example.com"}),
        ),
        ("task_stop", task.clone()),
        ("task_retry", task.clone()),
        ("task_approve", task),
        ("task_create", a_new_task()),
        (
            "project_move",
            json!({"project": "demo", "from": "dev-1", "to": "local"}),
        ),
        (
            "rule_enable",
            json!({"orchestrator": "dev-1", "project": "demo", "rule": "r",
                   "environment": "dev-1", "enabled": true}),
        ),
        (
            "rule_runs",
            json!({"orchestrator": "dev-1", "project": "demo", "rule": "r"}),
        ),
        (
            "project_agents",
            json!({"environment": "dev-1", "project": "demo"}),
        ),
    ]
}

#[test]
fn no_action_reaches_a_silent_or_incompatible_environment() {
    for (incompatible, code) in [(false, "unreachable"), (true, "incompatible_contract")] {
        let setup = setup();
        // Collected while it answered: what was seen then must not open the gate.
        setup.run("list_environments", json!({}));
        if incompatible {
            setup.fleet.world().incompatible.insert("dev-1".into());
        } else {
            setup.fleet.silence("dev-1");
        }
        setup.fleet.world().sent.clear();
        for (command, args) in actions() {
            assert_eq!(setup.code(command, args), code, "{command}");
        }
        assert!(setup.fleet.world().sent.is_empty(), "nothing was sent");
    }
}

#[test]
fn an_action_needs_a_listed_name_and_task_actions_need_the_orchestrator() {
    let setup = setup();
    for name in ["elsewhere", "agent@bare", ""] {
        let args = json!({"environment": name, "slug": "a"});
        assert_eq!(setup.code("workspace_down", args), "unknown_environment");
    }
    setup.fleet.world().no_orchestrator.insert("dev-1".into());
    let args = json!({"orchestrator": "dev-1", "task": "t1"});
    assert_eq!(setup.code("task_stop", args), "unreachable");
    assert!(setup.fleet.world().sent.is_empty());
}

#[test]
fn actions_send_exactly_their_command() {
    let setup = setup();
    let shown = json!({"task": a_task("waiting", json!("approval"))});
    setup.fleet.answer("dev-1", "task.show", shown);
    let created = json!({"task": a_task("waiting", Value::Null)});
    setup.fleet.answer("dev-1", "task.create", created);
    setup.fleet.answer("dev-1", "status", status_of(&["demo"]));
    setup.fleet.answer("local", "status", status_of(&[]));
    for (on, command) in [
        ("dev-1", "project.export"),
        ("local", "project.import"),
        ("local", "project.assign"),
        ("dev-1", "project.release"),
    ] {
        setup.fleet.answer(on, command, json!({}));
    }
    for command in [
        "task.approve",
        "task.stop",
        "task.retry",
        "worktree.remove",
        "route.remove",
        "environment.request-limit",
        "rule.enable",
        "project.definition",
    ] {
        setup.fleet.answer("dev-1", command, json!({}));
    }
    setup
        .fleet
        .answer("dev-1", "rule.runs", json!({"runs": []}));
    let mut workspace = sample()["workspaces"][0].clone();
    workspace["url"] = json!("https://a.example.com");
    for command in ["workspace.up", "workspace.show"] {
        setup.fleet.answer("dev-1", command, workspace.clone());
    }
    let route = json!({"host": "a.example.com", "url": null, "workspace": null, "status": null, "responds": null});
    setup
        .fleet
        .answer("dev-1", "route.list", json!({"routes": [route]}));
    let repository = json!({
        "project": "demo", "forge": "github.com", "dir": "/r",
        "remote": "github/acme/demo", "default_branch": "main",
        "key": {"fingerprint": "SHA256:k", "read": true, "write": true},
        "has_up_command": true, "min_version": null, "last_fetch": null,
    });
    setup.fleet.answer("dev-1", "repo.check", repository);
    for (command, args) in actions() {
        setup.run(command, args);
    }
    let one = |command| setup.fleet.sent(command).pop().unwrap().1;
    // Never `force`.
    assert_eq!(one("workspace.down"), json!({"slug": "a"}));
    let approval = json!({"task": "t1", "level": 3, "by": "operator"});
    assert_eq!(one("task.approve"), approval);
    assert_eq!(one("task.stop"), json!({"task": "t1"}));
    assert_eq!(one("task.retry"), json!({"task": "t1"}));
    let forced = json!({"environment": "dev-1", "slug": "a", "force": true});
    assert_eq!(setup.code("workspace_down", forced), "invalid_request");
}

#[test]
fn a_silent_environment_shows_what_was_read_last() {
    let mut setup = setup();
    let worktrees = json!({"worktrees": []});
    setup.fleet.answer("dev-1", "worktree.list", worktrees);
    let named = json!({"environment": "dev-1"});
    assert_eq!(
        setup.run("list_worktrees", named.clone())["observed_at"],
        Value::Null
    );
    let before = setup.run("list_environments", json!({}));
    assert_eq!(before[1]["status"], "ok");
    assert_eq!(before[2]["status"], "unconfirmed");

    setup.fleet.silence("dev-1");
    setup.restart();
    let after = setup.run("list_environments", json!({}));
    assert_eq!(after[1]["status"], "stale");
    for kept in [
        "info",
        "stats",
        "workspaces",
        "checks",
        "repositories",
        "version",
    ] {
        assert!(!after[1][kept].is_null(), "{kept}");
    }
    assert!(after[1]["last_contact"].is_string());
    assert!(setup.run("list_worktrees", named.clone())["observed_at"].is_string());
    // Nothing was ever read of its runs.
    assert_eq!(setup.code("list_runs", named.clone()), "unreachable");
    assert_eq!(setup.code("list_routes", named), "unreachable");
}

#[test]
fn an_environment_that_answers_shows_nothing_old() {
    let mut setup = setup();
    setup.run("list_environments", json!({}));
    let key = ("dev-1".to_string(), "environment.stats".to_string());
    setup.fleet.world().answers.remove(&key);
    setup.restart();
    let after = setup.run("list_environments", json!({}));
    assert_eq!(
        (&after[1]["status"], &after[1]["stats"]),
        (&json!("ok"), &Value::Null)
    );
}

#[test]
fn a_refusal_is_an_error_with_clean_text() {
    let setup = setup();
    setup.run("list_environments", json!({}));
    let code = ErrorCode::NotPermitted;
    setup.fleet.world().refused.insert("run.list".into(), code);
    let refused = setup
        .app
        .dispatch("list_runs", json!({"environment": "dev-1"}))
        .unwrap_err();
    assert_eq!(refused.code, "not_permitted");
    assert!(!refused.message.contains('\u{1b}'));
}

#[test]
fn a_silent_orchestrator_keeps_its_notifications_read() {
    let mut setup = setup();
    let listed = json!({"tasks": [{"id": "t1"}]});
    setup.fleet.answer("dev-1", "task.list", listed);
    let shown = json!({"task": a_task("failed", Value::Null)});
    setup.fleet.answer("dev-1", "task.show", shown);
    let failed = |issues: Value| {
        let all = issues.as_array().unwrap().clone();
        all.into_iter().find(|i| i["type"] == "task-failed")
    };
    let issue = failed(setup.run("attention", json!({}))).unwrap();
    setup.run("mark_read", json!({"ids": [issue["id"]]}));
    assert_eq!(
        failed(setup.run("attention", json!({}))).unwrap()["read"],
        true
    );

    setup.fleet.world().no_orchestrator.insert("dev-1".into());
    setup.restart();
    assert_eq!(setup.run("tasks", json!({}))["missing"], json!(["dev-1"]));
    assert!(failed(setup.run("attention", json!({}))).is_none());

    setup.fleet.world().no_orchestrator.clear();
    setup.restart();
    let again = failed(setup.run("attention", json!({}))).unwrap();
    assert_eq!((&again["id"], &again["read"]), (&issue["id"], &json!(true)));
}

fn listed(state: &str, count: usize) -> Vec<Value> {
    (0..count)
        .map(|n| json!({"id": format!("t{n:04}"), "state": state}))
        .collect()
}

#[test]
fn past_the_bound_the_tasks_left_out_are_old_finished_ones() {
    let setup = setup();
    // The orchestrator lists the oldest first.
    let mut all = listed("waiting", 1);
    all.extend(listed("done", 502).split_off(1));
    all.push(json!({"id": "t9999", "state": "done"}));
    setup
        .fleet
        .answer("dev-1", "task.list", json!({ "tasks": all }));
    let shown = json!({"task": a_task("done", Value::Null)});
    setup.fleet.answer("dev-1", "task.show", shown);

    let tasks = setup.run("tasks", json!({}));
    assert!(tasks["missing"]
        .as_array()
        .unwrap()
        .contains(&json!("dev-1")));
    let asked: Vec<String> = setup
        .fleet
        .sent("task.show")
        .into_iter()
        .filter(|(environment, _)| environment == "dev-1")
        .map(|(_, args)| args["task"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(asked.len(), 500);
    assert!(asked.contains(&"t0000".to_string()), "the unfinished one");
    assert!(asked.contains(&"t9999".to_string()), "the newest one");
    assert!(!asked.contains(&"t0001".to_string()), "the oldest finished");
}

#[test]
fn a_task_that_cannot_be_read_does_not_hide_the_others() {
    let setup = setup();
    let mut odd = a_task("failed", Value::Null);
    odd["state"] = json!("a-state-of-a-newer-version");
    // One answer serves every id of an environment: the odd one is on `local`.
    setup
        .fleet
        .answer("local", "task.list", json!({"tasks": listed("failed", 1)}));
    setup
        .fleet
        .answer("local", "task.show", json!({ "task": odd }));
    setup.fleet.answer(
        "dev-1",
        "task.list",
        json!({"tasks": [{"state": "failed"}, {"id": "t1", "state": "failed"}]}),
    );
    let shown = json!({"task": a_task("failed", Value::Null)});
    setup.fleet.answer("dev-1", "task.show", shown);

    let tasks = setup.run("tasks", json!({}));
    assert_eq!(tasks["items"].as_array().unwrap().len(), 1);
    assert_eq!(tasks["missing"], json!(["local", "dev-1"]));
}

#[test]
fn history_asks_only_what_is_missing_and_checks_it() {
    let setup = setup();
    let answer = json!({
        "from": "2026-12-22T00:00:00Z", "to": "2026-12-22T01:00:00Z", "step": 60,
        "points": [{"time": "2026-12-22T00:05:00Z", "cpu_percent_mean": 1.0,
                    "cpu_percent_max": 2.0, "mem_used_bytes_mean": 3, "mem_used_bytes_max": 4}]
    });
    setup.fleet.answer("dev-1", "environment.history", answer);
    let args = json!({"environment": "dev-1", "from": "2026-12-22T00:00:00Z",
                      "to": "2026-12-22T01:00:00Z", "step": 60});
    for _ in 0..2 {
        let curve = setup.run("history", args.clone());
        assert_eq!(curve["points"].as_array().unwrap().len(), 1);
    }
    assert_eq!(setup.fleet.sent("environment.history").len(), 1);
}

#[test]
fn the_shortcuts_setting_survives_a_restart() {
    let mut setup = setup();
    let first = setup.run("configuration", json!({}));
    assert_eq!(first["shortcuts_enabled"], true);
    setup.run("save_configuration", json!({"shortcuts_enabled": false}));
    setup.restart();
    let again = setup.run("configuration", json!({}));
    assert_eq!(again["shortcuts_enabled"], false);
    assert_eq!(again["thresholds"], json!({"cpu": 85, "memory": 85}));
}

#[test]
fn every_command_is_dispatched() {
    let setup = setup();
    for command in COMMANDS {
        // Arguments are checked per command: a wrong one is never an unknown command.
        let code = setup.code(command, json!({"nonsense": 1}));
        assert_eq!(code, "invalid_request", "{command}");
    }
    assert_eq!(setup.code("rm", json!({})), "unknown_command");
}

/// The TypeScript client invokes the names the core answers, all of them.
#[test]
fn the_view_invokes_exactly_these_commands() {
    let client = include_str!("../../spillway/ui/src/data/tauri.ts");
    let mut invoked: Vec<&str> = client
        .split("call(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    invoked.sort_unstable();
    let mut known = COMMANDS.to_vec();
    known.extend(SHELL_COMMANDS);
    known.sort_unstable();
    assert_eq!(invoked, known);
}

fn status_of(projects: &[&str]) -> Value {
    let projects: Vec<Value> = projects
        .iter()
        .map(|p| json!({"project": p, "environments": ["dev-1"]}))
        .collect();
    json!({"state": "running", "since": "2026-12-22T00:00:00Z", "projects": projects})
}

fn a_new_task() -> Value {
    json!({"orchestrator": "dev-1", "project": "demo", "title": "Add a field", "task_type": "code",
           "instructions": "Do it.", "level": 2, "agent": "dev-back"})
}

#[test]
fn a_task_is_created_with_exactly_what_was_given() {
    let setup = setup();
    let answer = json!({"task": a_task("waiting", Value::Null)});
    setup.fleet.answer("dev-1", "task.create", answer);
    assert_eq!(setup.run("task_create", a_new_task()), json!("t1"));
    let mut sent = a_new_task();
    let sent_fields = sent.as_object_mut().unwrap();
    sent_fields.remove("orchestrator");
    let kind = sent_fields.remove("task_type").unwrap();
    sent_fields.insert("type".into(), kind);
    assert_eq!(
        setup.fleet.sent("task.create"),
        [("dev-1".to_string(), sent)]
    );
}

#[test]
fn a_new_task_keeps_its_card() {
    let setup = setup();
    let answer = json!({"task": a_task("waiting", Value::Null)});
    setup.fleet.answer("dev-1", "task.create", answer);
    let card = json!({"id": "Ab12", "title": "Add a field", "list": "To do"});
    let mut args = a_new_task();
    args["card"] = card.clone();
    setup.run("task_create", args);
    assert_eq!(setup.fleet.sent("task.create")[0].1["card"], card);
}

#[test]
fn a_project_moves_from_one_orchestrator_to_another() {
    let setup = setup();
    setup.fleet.answer("dev-1", "status", status_of(&["demo"]));
    setup.fleet.answer("local", "status", status_of(&[]));
    let exported = json!({"environments": ["dev-1"], "max_attempts": 6,
                          "session_timeout_seconds": 60, "tasks": [{"id": "t1"}]});
    setup.fleet.answer("dev-1", "project.export", exported);
    setup.fleet.answer("local", "project.import", json!({}));
    setup.fleet.answer("local", "project.assign", json!({}));
    setup.fleet.answer("dev-1", "project.release", json!({}));
    let args = json!({"project": "demo", "from": "dev-1", "to": "local"});
    setup.run("project_move", args);
    assert_eq!(setup.fleet.sent("project.import").len(), 1);
    assert_eq!(setup.fleet.sent("project.release").len(), 1);
}

#[test]
fn a_move_the_new_orchestrator_refuses_gives_the_project_back() {
    let setup = setup();
    setup.fleet.answer("dev-1", "status", status_of(&["demo"]));
    setup.fleet.answer("local", "status", status_of(&[]));
    let exported = json!({"environments": ["dev-1"], "tasks": []});
    setup.fleet.answer("dev-1", "project.export", exported);
    // `local` does not know `project.assign` here; the old one does.
    setup.fleet.answer("dev-1", "project.assign", json!({}));
    let args = json!({"project": "demo", "from": "dev-1", "to": "local"});
    let refused = setup.app.dispatch("project_move", args).unwrap_err();
    assert_eq!(refused.code, "unknown_command");
    assert!(
        refused.message.contains("stays where it was"),
        "{}",
        refused.message
    );
    assert!(setup.fleet.sent("project.release").is_empty());
}

#[test]
fn a_provider_that_was_not_tested_is_listed_as_such() {
    let setup = setup();
    let provider = json!({"environment": "dev-1", "provider": "example",
                          "configured": true, "responds": null});
    let listed = json!({"providers": [provider]});
    setup.fleet.answer("dev-1", "provider.list", listed);
    let read = setup.run("configuration", json!({}));
    assert_eq!(read["providers"][0]["provider"], "example");
    assert_eq!(read["providers"][0]["responds"], Value::Null);
    setup.run("provider_test", json!({}));
    let asked = setup.fleet.sent("provider.list");
    assert_eq!(asked.last().unwrap().1, json!({"test": true}));
}

#[test]
fn thresholds_and_keys_are_saved_and_checked() {
    let mut setup = setup();
    let change = json!({"thresholds": {"cpu": 70, "memory": 90},
                        "shortcuts": {"go:overview": "z", "palette": "/"}});
    setup.run("save_configuration", change.clone());
    setup.restart();
    let read = setup.run("configuration", json!({}));
    assert_eq!(read["thresholds"], change["thresholds"]);
    assert_eq!(read["shortcuts"], change["shortcuts"]);
    // What is not given stays.
    assert_eq!(read["shortcuts_enabled"], true);
    for bad in [
        json!({"thresholds": {"cpu": 0, "memory": 90}}),
        json!({"thresholds": {"cpu": 70, "memory": 101}}),
        json!({"shortcuts": {"go:overview": "ab"}}),
        json!({"shortcuts": {"go:overview": "1"}}),
        json!({"shortcuts": {"go:overview": "z", "go:tasks": "z"}}),
        json!({"shortcuts": {"palette": "g"}}),
        json!({"shortcuts": {"nonsense": "a"}}),
    ] {
        assert_eq!(
            setup.code("save_configuration", bad.clone()),
            "invalid_request",
            "{bad}"
        );
    }
}

/// The form of a new task offers the values the journal accepts, all of them.
#[test]
fn the_view_offers_the_task_types_and_agents_of_the_journal() {
    let text = include_str!("../../spillway/ui/src/data/task-values.json");
    let offered: Value = serde_json::from_str(text).unwrap();
    let sorted = |key: &str| {
        let mut all: Vec<String> = serde_json::from_value(offered[key].clone()).unwrap();
        all.sort_unstable();
        all
    };
    let known = |all: &[&str]| {
        let mut all: Vec<String> = all.iter().map(|s| s.to_string()).collect();
        all.sort_unstable();
        all
    };
    assert_eq!(sorted("types"), known(&spillway_log::fields::TYPES));
    assert_eq!(sorted("agents"), known(&spillway_log::fields::AGENTS));
}

#[test]
fn workspace_and_leftover_actions_send_their_command_without_force() {
    let setup = setup();
    let workspace = sample()["workspaces"][0].clone();
    for command in ["workspace.up", "workspace.show"] {
        setup.fleet.answer("dev-1", command, workspace.clone());
    }
    for command in ["worktree.remove", "route.remove"] {
        setup.fleet.answer("dev-1", command, json!({}));
    }
    let new = json!({"environment": "dev-1", "project": "demo", "branch": "feat/x", "base": ""});
    assert_eq!(setup.run("workspace_up", new), workspace["slug"]);
    let based = json!({"environment": "dev-1", "project": "demo", "branch": "y", "base": "main"});
    setup.run("workspace_up", based);
    assert_eq!(
        setup.fleet.sent("workspace.up"),
        [
            ("dev-1".into(), json!({"repo": "demo", "branch": "feat/x"})),
            (
                "dev-1".into(),
                json!({"repo": "demo", "branch": "y", "base": "main"})
            ),
        ]
    );
    let args = json!({"environment": "dev-1", "path": "/w/a"});
    setup.run("worktree_remove", args);
    assert_eq!(
        setup.fleet.sent("worktree.remove"),
        [("dev-1".into(), json!({"path": "/w/a"}))]
    );
    let args = json!({"environment": "dev-1", "address": "a.example.com"});
    setup.run("route_remove", args);
    assert_eq!(
        setup.fleet.sent("route.remove"),
        [("dev-1".into(), json!({"address": "a.example.com"}))]
    );
}

#[test]
fn a_refused_removal_gives_its_code_and_a_clean_reason() {
    let setup = setup();
    for (command, contract, code, args) in [
        (
            "worktree_remove",
            "worktree.remove",
            ErrorCode::WorktreeDirty,
            json!({"environment": "dev-1", "path": "/w"}),
        ),
        (
            "route_remove",
            "route.remove",
            ErrorCode::RouteInUse,
            json!({"environment": "dev-1", "address": "a.example.com"}),
        ),
    ] {
        setup.fleet.world().refused.insert(contract.into(), code);
        let error = setup.app.dispatch(command, args).unwrap_err();
        assert_eq!(error.code, code.as_str());
        assert!(!error.message.contains('\u{1b}'), "{}", error.message);
    }
}

#[test]
fn a_probe_asks_for_it_and_gives_the_route_asked_for() {
    let setup = setup();
    let route = |host: &str, status: u16| json!({"host": host, "url": null, "workspace": null, "status": status, "responds": status == 200});
    let routes = json!({"routes": [route("a.example.com", 502), route("b.example.com", 200)]});
    setup.fleet.answer("dev-1", "route.list", routes);
    let args = json!({"environment": "dev-1", "host": "b.example.com"});
    assert_eq!(setup.run("route_probe", args), route("b.example.com", 200));
    assert_eq!(
        setup.fleet.sent("route.list"),
        [("dev-1".into(), json!({"probe": true}))]
    );
    let args = json!({"environment": "dev-1", "host": "c.example.com"});
    assert_eq!(setup.code("route_probe", args), "invalid_request");
}

#[test]
fn only_the_web_address_the_environment_gives_is_opened() {
    let setup = setup();
    let args = json!({"environment": "dev-1", "slug": "a"});
    let with_url = |url: Value| {
        let mut workspace = sample()["workspaces"][0].clone();
        workspace["url"] = url;
        setup.fleet.answer("dev-1", "workspace.show", workspace);
    };
    for (url, code) in [
        (Value::Null, "no_url"),
        (json!("file:///etc/passwd"), "invalid_url"),
    ] {
        with_url(url);
        assert_eq!(setup.code("workspace_open", args.clone()), code);
    }
    assert!(setup.fleet.world().opened.is_empty());
    with_url(json!("https://a.example.com"));
    setup.run("workspace_open", args);
    assert_eq!(setup.fleet.world().opened, ["https://a.example.com"]);
}

#[test]
fn the_first_launch_is_kept_and_checked() {
    let mut setup = setup();
    let first = setup.run("configuration", json!({}));
    assert_eq!(first["welcome"], json!({"closed": false, "skipped": []}));
    assert_eq!(first["version"], env!("CARGO_PKG_VERSION"));
    let welcome = json!({"closed": true, "skipped": ["github", "project"]});
    setup.run("save_configuration", json!({"welcome": welcome}));
    setup.restart();
    assert_eq!(setup.run("configuration", json!({}))["welcome"], welcome);
    // What is not given stays.
    setup.run("save_configuration", json!({"shortcuts_enabled": false}));
    assert_eq!(setup.run("configuration", json!({}))["welcome"], welcome);
    let bad = json!({"welcome": {"closed": false, "skipped": ["nonsense"]}});
    assert_eq!(setup.code("save_configuration", bad), "invalid_request");
}

#[test]
fn the_keys_of_the_new_actions_are_saved() {
    let setup = setup();
    let change = json!({"shortcuts": {"workspace-new": "w", "help": "h"}});
    let read = setup.run("save_configuration", change.clone());
    assert_eq!(read["shortcuts"], change["shortcuts"]);
}

#[test]
fn the_pinned_host_key_of_a_remote_environment_is_shown() {
    let s = setup();
    let all = s.run("list_environments", json!({}));
    assert_eq!(all[0]["fingerprint"], Value::Null);
    assert_eq!(all[1]["fingerprint"], json!("SHA256:agent@dev-1"));
}

#[test]
fn a_deploy_key_is_checked_on_its_environment_when_asked() {
    let s = setup();
    let args = json!({"environment": "dev-1", "project": "demo"});
    for (read, state) in [
        (json!(true), "active"),
        (json!(false), "revoked"),
        (Value::Null, "unknown"),
    ] {
        let repository = json!({
            "project": "demo", "forge": "github.com", "dir": "/r",
            "remote": "github/acme/demo", "default_branch": "main",
            "key": {"fingerprint": "SHA256:k", "read": read, "write": read},
            "has_up_command": true, "min_version": null, "last_fetch": null,
        });
        s.fleet.answer("dev-1", "repo.check", repository);
        assert_eq!(s.run("key_check", args.clone()), json!({"state": state}));
    }
    let sent = s.fleet.sent("repo.check");
    assert_eq!(sent[0], ("dev-1".to_string(), json!({"project": "demo"})));
    s.fleet.silence("dev-1");
    assert_eq!(s.code("key_check", args), "unreachable");
}

#[test]
fn a_refused_deploy_key_needs_attention_until_it_is_accepted_or_replaced() {
    let s = setup();
    let args = json!({"environment": "dev-1", "project": "demo"});
    let repository = |key: &str, read: Value| {
        json!({
            "project": "demo", "forge": "github.com", "dir": "/r",
            "remote": "github/acme/demo", "default_branch": "main",
            "key": {"fingerprint": key, "read": read, "write": read},
            "has_up_command": true, "min_version": null, "last_fetch": null,
        })
    };
    let listed = |key: &str| {
        s.fleet.answer(
            "dev-1",
            "repo.list",
            json!({"repositories": [repository(key, Value::Null)]}),
        );
    };
    let checked = |read: bool| {
        s.fleet
            .answer("dev-1", "repo.check", repository("SHA256:k", json!(read)));
        s.run("key_check", args.clone());
    };
    let refused = || {
        let issues = s.run("attention", json!({}));
        let found = issues.as_array().unwrap().iter();
        found
            .filter(|i| i["type"] == "key-revoked" && i["project"] == "demo")
            .count()
    };
    listed("SHA256:k");
    assert_eq!(refused(), 0);
    checked(false);
    assert_eq!(refused(), 1);
    checked(true);
    assert_eq!(refused(), 0);
    checked(false);
    listed("SHA256:new");
    // Any action drops the shared collection.
    s.run("check_environment", json!({"environment": "dev-1"}));
    assert_eq!(refused(), 0);
}

#[test]
fn a_limit_is_applied_or_left_pending_as_the_environment_answers() {
    let s = setup();
    let limit = |environment: &str, key: &str, value: u32| json!({"environment": environment, "key": key, "value": value});
    s.fleet
        .answer("dev-1", "environment.request-limit", json!({"limits": {}}));
    let asked = limit("dev-1", "max_workspaces", 6);
    assert_eq!(s.run("environment_limit", asked), json!({"pending": false}));
    let pending = json!({"request": {"kind": "limit", "value": 2, "state": "pending"}});
    s.fleet
        .answer("dev-1", "environment.request-limit", pending);
    let asked = limit("dev-1", "max_runs", 2);
    assert_eq!(s.run("environment_limit", asked), json!({"pending": true}));
    let sent = s.fleet.sent("environment.request-limit");
    assert_eq!(sent[0].1, json!({"max_workspaces": 6}));
    assert_eq!(sent[1].1, json!({"max_runs": 2}));
    for bad in [
        limit("dev-1", "max_workspaces", 0),
        limit("dev-1", "roles", 1),
    ] {
        assert_eq!(s.code("environment_limit", bad), "invalid_request");
    }
    assert_eq!(s.fleet.sent("environment.request-limit").len(), 2);
}

#[test]
fn an_environment_may_have_thresholds_of_its_own() {
    let s = setup();
    let file = s.folder.path().join("ui.toml");
    s.run(
        "save_configuration",
        json!({"thresholds": {"cpu": 90, "memory": 90}}),
    );
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(!written.contains("environment_thresholds"), "{written}");
    let saved = s.run(
        "save_configuration",
        json!({"environment_thresholds": {"dev-1": {"cpu": 1}}}),
    );
    assert_eq!(
        saved["environment_thresholds"],
        json!({"dev-1": {"cpu": 1}})
    );
    assert_eq!(saved["thresholds"], json!({"cpu": 90, "memory": 90}));
    let bad = json!({"environment_thresholds": {"dev-1": {"memory": 101}}});
    assert_eq!(s.code("save_configuration", bad), "invalid_request");
}

#[test]
fn the_rules_are_gathered_from_each_orchestrator_and_enabled_on_one() {
    let setup = setup();
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let mut project = fake["rules"][0].clone();
    project.as_object_mut().unwrap().remove("orchestrator");
    setup
        .fleet
        .answer("dev-1", "rule.list", json!({ "projects": [project] }));
    // `local` does not know the command: an older orchestrator.
    let rules = setup.run("rules", json!({}));
    assert_eq!(rules["missing"], json!(["local"]));
    assert_eq!(
        rules["items"],
        json!([fake["rules"][0]
            .as_object()
            .map(|p| {
                let mut p = p.clone();
                p.insert("orchestrator".into(), json!("dev-1"));
                p
            })
            .unwrap()])
    );

    let runs = &fake["rule_runs"]["demo-site/security"];
    setup
        .fleet
        .answer("dev-1", "rule.runs", json!({ "runs": runs }));
    let args = json!({"orchestrator": "dev-1", "project": "demo", "rule": "security"});
    assert_eq!(&setup.run("rule_runs", args), runs);

    setup.fleet.answer("dev-1", "rule.enable", json!({}));
    let sent = json!({"project": "demo", "rule": "security", "environment": "local",
                      "enabled": false});
    let mut args = sent.clone();
    args["orchestrator"] = json!("dev-1");
    setup.run("rule_enable", args);
    assert_eq!(
        setup.fleet.sent("rule.enable"),
        [("dev-1".to_string(), sent)]
    );
}

#[test]
fn the_agents_of_a_project_come_from_its_definition() {
    let setup = setup();
    let args = json!({"environment": "dev-1", "project": "demo"});
    let answer = |definition: Value| {
        let data = json!({"project": "demo", "base": "main", "definition": definition});
        setup.fleet.answer("dev-1", "project.definition", data);
    };
    answer(json!(
        "[project]\nsurfaces = [\"cli\"]\n[agents]\nreview-security = { enabled = false }\n"
    ));
    let read = setup.run("project_agents", args.clone());
    let agents = read["agents"].as_array().unwrap();
    let of = |key: &str| agents.iter().find(|a| a["key"] == key).unwrap();
    assert_eq!(read["defined"], true);
    assert_eq!(of("review-security")["active"], false);
    assert_eq!(of("review-security")["reason"], "override: disabled");
    assert_eq!(of("dev-front")["active"], false);
    assert_eq!(of("fixer")["active"], true);
    assert!(agents.iter().all(|a| a["kind"] == "agent"));

    answer(Value::Null);
    let read = setup.run("project_agents", args.clone());
    assert_eq!(read["defined"], false);
    assert!(read["agents"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["active"] == true));

    answer(json!("not toml ="));
    assert_eq!(setup.code("project_agents", args), "definition_invalid");
}

#[test]
fn the_form_for_a_new_github_app_is_opened_without_an_address_from_the_view() {
    let s = setup();
    s.run("github_app_open", json!({}));
    let opened = s.fleet.world().opened.clone();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].starts_with("https://github.com/settings/apps/new?"));
    let with_address = json!({"url": "https://example.com"});
    assert_eq!(s.code("github_app_open", with_address), "invalid_request");
}

/// The lines of the journal the workstation recorded, the newest first.
fn observed(setup: &Setup) -> Vec<Value> {
    let lines = setup.run("journal", json!({}));
    let lines = lines["items"].as_array().unwrap().clone();
    let events = lines.into_iter().filter(|l| l["event"].is_object());
    events.collect()
}

#[test]
fn the_journal_joins_what_each_one_records() {
    let mut setup = setup();
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let attempt = fake["journal"]
        .as_array()
        .and_then(|lines| lines.iter().find_map(|l| l.get("entry")))
        .unwrap()
        .clone();
    let mut written = attempt.clone();
    written["v"] = json!(1);
    setup
        .fleet
        .answer("dev-1", "journal.export", json!({"events": [written]}));
    let mut pass = fake["rule_runs"]["demo-site/security"][0].clone();
    pass["project"] = json!("demo-site");
    pass["rule"] = json!("security");
    pass["note"] = json!("what the agent said");
    setup
        .fleet
        .answer("dev-1", "rule.runs", json!({"runs": [pass]}));
    // The first reading is the starting point.
    let arrived = observed(&setup);
    assert_eq!(arrived.len(), 2, "{arrived:?}");
    assert!(arrived
        .iter()
        .all(|l| l["event"]["type"] == "environment-added"));

    setup
        .fleet
        .answer("dev-1", "workspace.list", json!({"workspaces": []}));
    setup.fleet.silence("local");
    setup.restart();
    let journal = setup.run("journal", json!({}));
    assert_eq!(journal["missing"], json!(["local"]));
    let lines = journal["items"].as_array().unwrap();
    let of = |key: &str| lines.iter().find(|l| l[key].is_object()).unwrap();
    assert_eq!(of("entry")["entry"], attempt);
    assert_eq!(of("entry")["at"], attempt["at"]);
    let pass = of("pass");
    // `local` is the environment of the orchestrator that says it.
    assert_eq!(pass["environment"], "dev-1");
    assert_eq!(pass["pass"]["result"], "done");
    assert!(!journal.to_string().contains("what the agent said"));
    let types: Vec<_> = observed(&setup)
        .iter()
        .map(|l| (l["environment"].clone(), l["event"]["type"].clone()))
        .collect();
    assert!(types.contains(&(json!("dev-1"), json!("workspace-removed"))));
    assert!(types.contains(&(json!("local"), json!("environment-status"))));
    let times: Vec<&str> = lines.iter().map(|l| l["at"].as_str().unwrap()).collect();
    assert!(times.windows(2).all(|w| w[0] >= w[1]), "{times:?}");
}

#[test]
fn an_orchestrator_and_its_projects_are_followed() {
    let mut setup = setup();
    setup.fleet.answer("dev-1", "status", status_of(&["demo"]));
    setup.run("orchestrators", json!({}));
    let before = observed(&setup).len();
    setup.fleet.answer("dev-1", "status", status_of(&[]));
    setup.restart();
    setup.run("orchestrators", json!({}));
    let after = observed(&setup);
    assert_eq!(after.len(), before + 1, "{after:?}");
    assert!(after
        .iter()
        .any(|l| l["event"] == json!({"type": "project-released", "project": "demo"})));
}

#[test]
fn what_ended_is_notified_and_marked() {
    let mut setup = setup();
    let key = ("dev-1".to_string(), "environment.info".to_string());
    let mut info = setup.fleet.world().answers[&key].clone();
    info["roles"] = json!(["dev", "runner", "orchestrator"]);
    setup.fleet.answer("dev-1", "environment.info", info);
    setup.run("list_environments", json!({}));

    let mut task = a_task("done", Value::Null);
    task["pull_request"] = json!({"number": 8, "title": "x", "state": "merged"});
    setup
        .fleet
        .answer("dev-1", "task.list", json!({"tasks": [task]}));
    // After the first reading, whatever the time it takes.
    let soon = "2026-12-27T00:00:00Z".parse::<jiff::Timestamp>().unwrap();
    let at = soon.max(jiff::Timestamp::now()).to_string();
    let event = |seq: u64, kind: &str| {
        json!({"seq": seq, "at": at, "type": kind, "task": "t1", "project": "demo",
               "environment": "dev-1"})
    };
    let events = json!({"events": [event(1, "task.failed"), event(2, "task.done"),
                                   event(3, "task.of_the_future")]});
    setup.fleet.answer("dev-1", "event.list", events);
    // A run whose commit the queue did not record.
    let run = json!({"id": "r1", "project": "demo", "commit": null, "task": "e2e",
                     "state": "failed", "exit_code": 1, "started_at": at, "finished_at": at,
                     "source": "local"});
    setup
        .fleet
        .answer("dev-1", "run.list", json!({"runs": [run]}));
    setup.restart();
    let notices = setup.run("notices", json!({}));
    // `local` has an orchestrator that does not know the command.
    assert_eq!(notices["missing"], json!(["local"]));
    let items = notices["items"].as_array().unwrap();
    let types: Vec<_> = items.iter().map(|n| n["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["run-failed", "pull-request-merged"]);
    assert_eq!(items[1]["number"], 8);

    let read = |setup: &Setup| setup.run("notices", json!({}))["items"][0]["read"].clone();
    let ids = json!([items[0]["id"]]);
    setup.run("mark_read", json!({"ids": ids}));
    assert_eq!(read(&setup), true);
    setup.run("mark_read", json!({"ids": ids, "read": false}));
    assert_eq!(read(&setup), false);
    // The marks are read again, not what has ended.
    let asked = |command: &str| setup.fleet.sent(command).len();
    assert_eq!((asked("event.list"), asked("run.list")), (2, 1));
}

#[test]
fn every_page_of_the_events_is_read() {
    let setup = setup();
    let events: Vec<Value> = (1..=1000)
        .map(|seq| {
            json!({"seq": seq, "at": "2026-12-23T08:00:00Z", "type": "task.done", "task": "t",
                   "project": "demo", "environment": "dev-1"})
        })
        .collect();
    setup
        .fleet
        .answer("dev-1", "event.list", json!({ "events": events }));
    setup.run("activity", json!({}));
    let asked = setup.fleet.sent("event.list");
    let after: Vec<&Value> = asked
        .iter()
        .filter(|(e, _)| e == "dev-1")
        .map(|(_, a)| &a["after"])
        .collect();
    assert_eq!(after, [&json!(0), &json!(1000)]);
}

#[test]
fn the_watcher_tells_what_is_new_once_and_counts_for_the_icon() {
    let mut setup = setup();
    let first = setup.app.watch(false).unwrap();
    assert_eq!(first.alerts, [], "what is already there is on the screen");
    let waiting = first.waiting;

    setup.fleet.silence("dev-1");
    setup.restart();
    let watched = setup.app.watch(false).unwrap();
    let titles: Vec<_> = watched.alerts.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["Environnement injoignable"]);
    assert_eq!(watched.alerts[0].body, "dev-1");
    assert!(watched.waiting > waiting);
    // Not again, after a restart either.
    setup.restart();
    assert_eq!(setup.app.watch(false).unwrap().alerts, []);
}

#[test]
fn the_choices_about_the_alerts_are_kept_and_written_only_once_changed() {
    let setup = setup();
    let file = setup.folder.path().join("ui.toml");
    let on = setup.run("configuration", json!({}))["notifications"].clone();
    assert_eq!(on["task_done"], json!(true));
    assert_eq!(on["update"], json!(false));
    setup.run("save_configuration", json!({"shortcuts_enabled": true}));
    assert!(!fs::read_to_string(&file).unwrap().contains("notifications"));

    let mut chosen = on;
    chosen["tray"] = json!(false);
    let saved = setup.run("save_configuration", json!({"notifications": chosen}));
    assert_eq!(saved["notifications"], chosen);
    assert!(!setup.app.notifications().unwrap().tray);
    let bad = json!({"notifications": {"nonsense": true}});
    assert_eq!(setup.code("save_configuration", bad), "invalid_request");
}
