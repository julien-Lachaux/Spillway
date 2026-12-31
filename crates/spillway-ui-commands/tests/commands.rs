//! The commands over a made-up fleet: what reaches an environment, and what the view gets back.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use spillway_common::approval::{hex, CoveredFile, Omitted, Reviewed};
use spillway_common::envelope::{ContractError, ErrorCode, VersionInfo};
use spillway_ui_commands::{
    App, Fleet, Key, Member, Problem, Program, Refused, Unlock, COMMANDS, SHELL_COMMANDS,
};

const FAKE: &str = include_str!("../../spillway/ui/src/data/fake.json");

/// What a local call says without its program.
const NOT_THERE: &str = "spillway-env is not on this workstation";

#[derive(Default)]
struct World {
    /// `environment` -> `command` -> the data answered.
    answers: HashMap<(String, String), Value>,
    silent: HashSet<String>,
    /// The workstation has no `spillway-env`.
    not_installed: bool,
    incompatible: HashSet<String>,
    /// Orchestrators that do not answer while their environment does.
    no_orchestrator: HashSet<String>,
    refused: HashMap<String, ErrorCode>,
    /// What a refusal of this command says.
    says: HashMap<String, String>,
    /// Every command sent: `environment command args`.
    sent: Vec<(String, String, Value)>,
    opened: Vec<String>,
    /// It stops answering at this command.
    silent_from: Option<&'static str>,
    /// Calls under the operator account: environment, program, what opened the key, args.
    operator: Vec<(String, Program, String, Value)>,
    /// Environments where the operator key opens nothing.
    closed: HashSet<String>,
    wrong_passphrase: bool,
    /// Environments besides `local` and `dev-1`.
    more: Vec<String>,
    /// Environments that refuse to move a project out of its group.
    stuck: HashSet<String>,
    /// What the orchestrator of the workstation is here: a script. `None`: it is not installed.
    orchestrator: Option<&'static str>,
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
    fn latest_release(&self) -> Result<Option<String>, String> {
        Ok(Some("999.0.0".into()))
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        self.world().opened.push(url.into());
        Ok(())
    }

    fn orchestrator(&self) -> Result<Command, String> {
        let script = self.world().orchestrator.ok_or("not on this workstation")?;
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        Ok(command)
    }

    fn members(&self) -> Result<Vec<Member>, String> {
        let named = |name: &str, address: Option<&str>| Member {
            name: Some(name.into()),
            address: address.map(String::from),
            fingerprint: address.map(|a| format!("SHA256:{a}")),
        };
        let mut all = vec![
            named("local", None),
            named("dev-1", Some("agent@dev-1")),
            Member {
                name: None,
                address: Some("agent@bare".into()),
                fingerprint: None,
            },
        ];
        let world = self.world();
        all.extend(world.more.iter().map(|name| named(name, Some(name))));
        Ok(all)
    }

    fn version(&self, environment: &str, program: Program) -> Result<VersionInfo, Problem> {
        let world = self.world();
        if world.not_installed && environment == "local" {
            return Err(Problem::Unreachable(NOT_THERE.into()));
        }
        if world.silent.contains(environment) {
            return Err(Problem::Unreachable("no route".into()));
        }
        if world.incompatible.contains(environment) {
            return Err(Problem::Incompatible("incompatible: update".into()));
        }
        if program == Program::Orchestrator && world.no_orchestrator.contains(environment) {
            let why = match environment {
                "local" => "spillway-orchestrator is not on this workstation",
                _ => "not running",
            };
            return Err(Problem::Unreachable(why.into()));
        }
        Ok(VersionInfo::current())
    }

    fn operator_call(
        &self,
        environment: &str,
        _: &Key,
        unlock: &Unlock,
        program: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Refused> {
        let how = match unlock {
            Unlock::Agent => "agent".to_string(),
            Unlock::Passphrase(_) => "passphrase".to_string(),
        };
        let mut world = self.world();
        if world.wrong_passphrase {
            return Err(Refused::Passphrase);
        }
        if world.closed.contains(environment) {
            return Err(Refused::Key("not accepted".into()));
        }
        let args = Value::Object(args);
        world
            .operator
            .push((environment.into(), program, how, args));
        let key = (environment.to_string(), command.to_string());
        Ok(world.answers.get(&key).cloned().unwrap_or(json!({})))
    }

    fn call(
        &self,
        environment: &str,
        _: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Problem> {
        let mut world = self.world();
        let grouped = args
            .get("project")
            .and_then(Value::as_str)
            .is_some_and(|project| project.contains('/'));
        world
            .sent
            .push((environment.into(), command.into(), Value::Object(args)));
        if command == "repo.move" && grouped && world.stuck.contains(environment) {
            return Err(Problem::Unreachable("no route".into()));
        }
        if world.silent_from == Some(command) {
            world.silent.insert(environment.into());
        }
        if world.silent.contains(environment) {
            return Err(Problem::Unreachable("no route".into()));
        }
        if let Some(code) = world.refused.get(command) {
            return Err(Problem::Refused(ContractError::new(
                *code,
                world
                    .says
                    .get(command)
                    .map_or("refused\u{1b}[2J", String::as_str),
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
        (
            "task_approve",
            json!({"orchestrator": "dev-1", "task": "t1", "repository": "acme/demo", "passphrase": "x"}),
        ),
        ("task_review", task),
        (
            "trust_change",
            json!({"environment": "dev-1", "repository": "github.com/acme/demo",
                   "trusted": true, "passphrase": "x"}),
        ),
        (
            "task_lower_level",
            json!({"orchestrator": "dev-1", "task": "t1", "level": 4}),
        ),
        ("task_create", a_new_task()),
        (
            "project_move",
            json!({"project": "demo", "from": "dev-1", "to": "local"}),
        ),
        (
            "rule_enable",
            json!({"orchestrator": "dev-1", "project": "demo", "rule": "r",
                   "environment": "dev-1", "enabled": false}),
        ),
        (
            "rule_runs",
            json!({"orchestrator": "dev-1", "project": "demo", "rule": "r"}),
        ),
        (
            "project_agents",
            json!({"environment": "dev-1", "project": "demo"}),
        ),
        ("group_sync", sync_context()),
    ]
}

/// They go through the client itself: `publication.rs` runs them.
fn publications() -> Vec<(&'static str, Value)> {
    let task = json!({"orchestrator": "dev-1", "task": "t1"});
    vec![
        ("task_publication_recap", task.clone()),
        ("task_sync", task.clone()),
        ("task_done", task),
        (
            "task_publish",
            json!({"orchestrator": "dev-1", "task": "t1", "title": "A search field",
                "commit": "0"}),
        ),
    ]
}

const CONTEXT: &str = "github/acme/context";

fn sync_context() -> Value {
    json!({"environment": "dev-1", "group": "shop", "context": CONTEXT})
}

/// `shop` as one environment says it.
fn shop(repository: &str, updated_at: &str) -> Value {
    json!({
        "name": "shop", "description": "Site and API", "projects": [],
        "context": {
            "remote": repository, "dir": "/g/shop/context", "cloned": false, "commit": null,
            "last_fetch": null, "key": {"fingerprint": null},
        },
        "updated_at": updated_at,
    })
}

fn accepted_key(read: bool) -> Value {
    json!({"project": "context", "public_key": "ssh-ed25519 AAAA", "fingerprint": "SHA256:k",
           "key_title": "spillway dev-1", "read": read})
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
        let args = json!({"environment": "dev-1", "slug": "a"});
        let merged = [("workspace_down_merged", args)];
        for (command, args) in actions().into_iter().chain(publications()).chain(merged) {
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
        "task.lower-level",
        "task.stop",
        "task.retry",
        "task.review",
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
    let groups = json!({"groups": [shop(CONTEXT, "2026-12-26T10:00:00Z")]});
    setup.fleet.answer("dev-1", "group.list", groups);
    setup
        .fleet
        .answer("dev-1", "repo.prepare", accepted_key(true));
    setup.fleet.answer("dev-1", "group.sync", json!({}));
    let list = trusted(&["github.com/acme/demo"]);
    setup.fleet.answer("dev-1", "trust.add", list);
    for (command, args) in actions() {
        setup.run(command, args);
    }
    let one = |command| setup.fleet.sent(command).pop().unwrap().1;
    // Never `force`.
    assert_eq!(one("workspace.down"), json!({"slug": "a"}));
    // Only the operator account approves on a remote orchestrator.
    assert!(setup.fleet.sent("task.approve").is_empty());
    let lowered = json!({"task": "t1", "level": 4});
    assert_eq!(one("task.lower-level"), lowered);
    assert_eq!(one("task.stop"), json!({"task": "t1"}));
    assert_eq!(one("task.retry"), json!({"task": "t1"}));
    assert_eq!(one("task.review"), json!({"task": "t1"}));
    let forced = json!({"environment": "dev-1", "slug": "a", "force": true});
    assert_eq!(setup.code("workspace_down", forced), "invalid_request");
}

#[test]
fn a_workstation_without_spillway_env_is_not_a_failure() {
    let setup = setup();
    setup.fleet.world().not_installed = true;
    let local = setup.run("list_environments", json!({}))[0].clone();
    assert_eq!(local["status"], "absent");
    assert_eq!(local["code"], "not_installed");
    assert!(local["reason"].as_str().unwrap().ends_with(NOT_THERE));
    let issues = setup.run("attention", json!({}));
    let of_local = |i: &&Value| i["environment"] == "local";
    assert_eq!(issues.as_array().unwrap().iter().find(of_local), None);
    // Nor is anything of it missing elsewhere.
    for command in [
        "journal",
        "approvals",
        "tasks",
        "activity",
        "rules",
        "notices",
    ] {
        let missing = setup.run(command, json!({}))["missing"].to_string();
        assert!(!missing.contains("local"), "{command}: {missing}");
    }
    // An action says why, and nothing is sent.
    let named = json!({"environment": "local"});
    assert_eq!(setup.code("check_environment", named), "not_installed");
    assert!(setup
        .fleet
        .sent("environment.check")
        .iter()
        .all(|(e, _)| e != "local"));
}

#[test]
fn a_spillway_env_that_is_gone_is_a_failure_and_keeps_what_was_read() {
    let mut setup = setup();
    setup.run("list_environments", json!({}));
    setup.fleet.world().not_installed = true;
    setup.restart();
    let local = setup.run("list_environments", json!({}))[0].clone();
    assert_eq!(local["status"], "stale");
    assert_eq!(local["code"], "not_installed");
    assert!(!local["workspaces"].is_null());
    let issues = setup.run("attention", json!({}));
    let found = issues
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["environment"] == "local" && i["type"] == "status");
    assert!(found);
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
fn nothing_more_is_asked_of_an_environment_that_stops_answering() {
    let setup = setup();
    setup.fleet.world().silent_from = Some("workspace.list");
    let shown = setup.run("list_environments", json!({}));
    assert_eq!(shown[1]["status"], "stale");
    assert_eq!(shown[1]["code"], "unreachable");
    assert!(!shown[1]["info"].is_null());
    for command in [
        "environment.stats",
        "environment.check",
        "repo.list",
        "group.list",
    ] {
        assert!(setup.fleet.sent(command).is_empty(), "{command}");
    }
}

#[test]
fn an_environment_that_refuses_its_state_says_with_which_code() {
    let setup = setup();
    let refused = ("environment.info".into(), ErrorCode::NotConfigured);
    setup.fleet.world().refused.extend([refused]);
    let shown = setup.run("list_environments", json!({}));
    assert_eq!(shown[1]["status"], "error");
    assert_eq!(shown[1]["code"], "not_configured");
    let said = setup.run("attention", json!({}));
    let issue = said
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["type"] == "status" && i["status"] == "error");
    assert_eq!(issue.unwrap()["code"], "not_configured");
    // The rest was still asked.
    assert!(!setup.fleet.sent("repo.list").is_empty());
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
fn lines_of_the_journal_that_cannot_be_read_are_counted() {
    let Setup {
        fleet,
        app,
        folder: _folder,
    } = setup();
    let approval = |id: &str| {
        json!({"v": 1, "event": "approve", "id": id, "at": "2026-12-20T10:00:00Z",
               "task": "t-1", "level": 5, "by": "operator"})
    };
    // One line the environment could not read, two this client does not know.
    let events = json!([approval("a"), {"event": "from-later"}, "not a line"]);
    fleet.answer(
        "local",
        "journal.export",
        json!({"events": events, "skipped": 1}),
    );
    fleet.answer("dev-1", "journal.export", json!({"events": []}));
    for name in ["local", "dev-1"] {
        fleet.answer(name, "rule.runs", json!({"runs": []}));
    }
    let journal = app.dispatch("journal", json!({})).unwrap();
    let lines = journal["items"].as_array().unwrap();
    let attempts = lines.iter().filter(|l| l["entry"].is_object()).count();
    assert_eq!(attempts, 1, "{journal}");
    assert_eq!(journal["missing"], json!([]));
    assert_eq!(
        journal["unreadable"],
        json!([{"environment": "local", "lines": 3}])
    );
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

/// A fleet where `on` holds the clone of `acme/demo`, in a group.
fn deployed(on: &str) -> Setup {
    let setup = setup();
    let clone = json!({
        "project": "shop/demo", "forge": "github.com", "dir": "/r",
        "remote": "github/Acme/demo", "default_branch": "main",
        "key": {"fingerprint": "SHA256:k", "read": true, "write": true},
        "has_up_command": true, "min_version": null, "last_fetch": null,
    });
    setup
        .fleet
        .answer(on, "repo.list", json!({"repositories": [clone]}));
    for name in ["local", "dev-1"] {
        setup.fleet.answer(name, "status", status_of(&[]));
        setup.fleet.answer(name, "project.assign", json!({}));
    }
    setup
}

fn choose_orchestrator(setup: &Setup, name: &str) {
    let defaults = json!({"orchestrator": name, "execution": ""});
    setup.run("save_configuration", json!({ "defaults": defaults }));
}

#[test]
fn a_deployed_project_goes_to_the_orchestrator_chosen_for_new_ones() {
    let args = json!({"environment": "dev-1", "repository": "acme/demo"});
    for (chosen, target) in [("", "local"), ("dev-1", "dev-1")] {
        let setup = deployed("dev-1");
        choose_orchestrator(&setup, chosen);
        assert_eq!(
            setup.run("project_assign", args.clone()),
            json!({"orchestrator": target, "already": false})
        );
        // Named without its group, as an orchestrator does.
        let sent = json!({"project": "demo", "environments": ["dev-1"]});
        assert_eq!(
            setup.fleet.sent("project.assign"),
            [(target.to_string(), sent)]
        );
    }

    // Already managed: it stays where it is, whatever was chosen.
    let setup = deployed("dev-1");
    setup.fleet.answer("dev-1", "status", status_of(&["demo"]));
    assert_eq!(
        setup.run("project_assign", args.clone()),
        json!({"orchestrator": "dev-1", "already": true})
    );
    assert!(setup.fleet.sent("project.assign").is_empty());

    let other = json!({"environment": "dev-1", "repository": "acme/other"});
    assert_eq!(setup.code("project_assign", other), "unknown_project");
    let bad = json!({"environment": "dev-1", "repository": "demo"});
    assert_eq!(setup.code("project_assign", bad), "invalid_request");
}

#[test]
fn a_deployed_project_is_given_to_no_orchestrator_that_cannot_have_it() {
    // Another orchestrator does not answer: it may manage the project.
    let setup = deployed("dev-1");
    setup
        .fleet
        .world()
        .no_orchestrator
        .insert("dev-1".to_string());
    let args = json!({"environment": "dev-1", "repository": "acme/demo"});
    let refused = setup.app.dispatch("project_assign", args.clone());
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, "orchestrator_silent");
    assert_eq!(refused.subject.as_deref(), Some("dev-1"));

    // The clone is on the workstation, which a remote orchestrator cannot reach.
    let setup = deployed("local");
    choose_orchestrator(&setup, "dev-1");
    let here = json!({"environment": "local", "repository": "acme/demo"});
    assert_eq!(setup.code("project_assign", here), "orchestrator_elsewhere");

    // The chosen one lost its role; the workstation without one is no failure.
    let setup = deployed("dev-1");
    let mut info = sample()["info"].clone();
    info["roles"] = json!(["dev"]);
    for name in ["local", "dev-1"] {
        setup.fleet.answer(name, "environment.info", info.clone());
    }
    setup.fleet.world().no_orchestrator.insert("local".into());
    assert_eq!(
        setup.run("project_assign", args.clone()),
        json!({"orchestrator": null, "already": false})
    );
    choose_orchestrator(&setup, "dev-1");
    assert_eq!(setup.code("project_assign", args), "orchestrator_missing");
    assert!(setup.fleet.sent("project.assign").is_empty());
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
    // The new one removes what it took, the old one releases nothing.
    let released = setup.fleet.sent("project.release");
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].0, "local");
}

#[test]
fn a_project_is_stopped_and_started_on_its_orchestrator() {
    let setup = setup();
    setup.fleet.answer("dev-1", "project.stop", json!({}));
    setup.fleet.answer("dev-1", "project.start", json!({}));
    let one = json!({"orchestrator": "dev-1", "project": "demo"});
    let mut stop = one.clone();
    stop["stop_tasks"] = json!(true);
    setup.run("project_stop", stop);
    setup.run("project_start", one.clone());
    let sent = |command: &str| setup.fleet.sent(command)[0].1.clone();
    assert_eq!(
        sent("project.stop"),
        json!({"project": "demo", "stop_tasks": true})
    );
    assert_eq!(sent("project.start"), json!({"project": "demo"}));
    // Whether tasks may be stopped is always said.
    assert_eq!(setup.code("project_stop", one), "invalid_request");

    let mut status = status_of(&["demo", "other"]);
    status["projects"][0]["stopped_at"] = json!("2026-12-22T00:00:00Z");
    setup.fleet.answer("dev-1", "status", status);
    let all = setup.run("orchestrators", json!({}));
    let read = all
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["environment"] == "dev-1")
        .unwrap();
    assert_eq!(read["projects"], json!(["demo", "other"]));
    assert_eq!(read["stopped"], json!(["demo"]));
}

#[test]
fn a_provider_that_was_not_tested_is_listed_as_such() {
    let setup = setup();
    let provider = json!({"provider": "example",
                          "configured": true, "responds": null});
    let listed = json!({"providers": [provider]});
    setup.fleet.answer("dev-1", "provider.check", listed);
    let read = setup.run("configuration", json!({}));
    assert_eq!(read["providers"][0]["provider"], "example");
    assert_eq!(read["providers"][0]["environment"], "dev-1");
    assert_eq!(read["providers"][0]["responds"], Value::Null);
    setup.run("provider_test", json!({}));
    let asked = setup.fleet.sent("provider.check");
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
    let bad = json!({"welcome": {"closed": false, "skipped": [], "step": "nonsense"}});
    assert_eq!(setup.code("save_configuration", bad), "invalid_request");
}

#[test]
fn the_first_launch_keeps_the_step_it_was_left_at() {
    let mut setup = setup();
    // A file of a client that did not keep it.
    let file = setup.folder.path().join("ui.toml");
    std::fs::write(
        &file,
        "[welcome]\nclosed = false\nskipped = [\"environment\"]\n",
    )
    .unwrap();
    setup.restart();
    let before = json!({"closed": false, "skipped": ["environment"]});
    assert_eq!(setup.run("configuration", json!({}))["welcome"], before);

    let left = json!({"closed": false, "skipped": ["environment"], "step": "github"});
    setup.run("save_configuration", json!({"welcome": left}));
    setup.restart();
    assert_eq!(setup.run("configuration", json!({}))["welcome"], left);

    // Finished: nothing of it stays in the file.
    let closed = json!({"closed": true, "skipped": ["environment"]});
    setup.run("save_configuration", json!({"welcome": closed}));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("step"));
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
fn only_the_public_half_of_the_key_of_a_known_clone_is_shown() {
    let s = setup();
    let args = json!({"environment": "dev-1", "project": "demo"});
    let list = |remote: &str| {
        let repository = json!({
            "project": "demo", "forge": "github.com", "dir": "/r", "remote": remote,
            "default_branch": "main", "key": {"fingerprint": "SHA256:k"},
            "has_up_command": true, "min_version": null, "last_fetch": null,
        });
        let answer = json!({"repositories": [repository]});
        s.fleet.answer("dev-1", "repo.list", answer);
        s.run("check_environment", json!({"environment": "dev-1"}));
    };
    let prepared = json!({"project": "demo", "public_key": "ssh-ed25519 AAAA\u{1b}[2J",
        "fingerprint": "SHA256:k", "key_title": "spillway dev-1", "read": false});
    s.fleet.answer("dev-1", "repo.prepare", prepared);
    list("gitlab/acme/demo");
    assert_eq!(s.code("key_show", args.clone()), "invalid_request");
    list("github/acme/demo");
    let shown = s.run("key_show", args.clone());
    assert_eq!(shown["title"], "spillway dev-1");
    assert!(!shown["public_key"].as_str().unwrap().contains('\u{1b}'));
    assert_eq!(shown.as_object().unwrap().len(), 2);
    let other = json!({"environment": "dev-1", "project": "other"});
    assert_eq!(s.code("key_show", other), "invalid_request");
    // Asked for the known clone only, and never with `rotate`.
    let url = json!({"url": "git@github.com:acme/demo.git"});
    assert_eq!(s.fleet.sent("repo.prepare"), [("dev-1".to_string(), url)]);
    s.fleet.silence("dev-1");
    assert_eq!(s.code("key_show", args), "unreachable");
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
fn roles_and_runner_are_applied_or_left_pending() {
    let s = setup();
    let request = |state: &str| json!({"request": {"kind": "roles", "value": [], "state": state}});
    s.fleet
        .answer("local", "environment.request-roles", request("done"));
    s.fleet
        .answer("dev-1", "environment.request-runner", request("pending"));
    let args = json!({"environment": "local", "roles": ["dev", "orchestrator"]});
    assert_eq!(s.run("environment_roles", args), json!({"pending": false}));
    for runner in [json!(null), json!("dev-1")] {
        let args = json!({"environment": "dev-1", "runner": runner});
        assert_eq!(s.run("environment_runner", args), json!({"pending": true}));
    }
    let roles = s.fleet.sent("environment.request-roles");
    assert_eq!(roles[0].1, json!({"roles": ["dev", "orchestrator"]}));
    let runner = s.fleet.sent("environment.request-runner");
    assert_eq!(runner[0].1, json!({"runner": null}));
    assert_eq!(runner[1].1, json!({"runner": "dev-1"}));
}

#[test]
fn a_refusal_of_the_environment_reaches_the_view() {
    let s = setup();
    s.fleet.world().refused.insert(
        "environment.request-roles".into(),
        ErrorCode::InvalidRequest,
    );
    let args = json!({"environment": "dev-1", "roles": ["dev"]});
    assert_eq!(s.code("environment_roles", args), "invalid_request");
}

#[test]
fn the_identity_is_read_and_set_without_an_address_coming_back() {
    let s = setup();
    let status = json!({"operator_set": true, "use_config_only": true,
                        "emails": {"github": true, "gitlab": false}});
    s.fleet.answer("dev-1", "identity.status", status.clone());
    s.fleet.answer("dev-1", "identity.setup", status.clone());
    let of = json!({"environment": "dev-1"});
    assert_eq!(s.run("identity_status", of), status);
    let args = json!({"environment": "dev-1", "github": "a@example.com",
                      "gitlab": "b@example.com"});
    assert_eq!(s.run("identity_setup", args), status);
    let sent = s.fleet.sent("identity.setup");
    let emails = json!({"github": "a@example.com", "gitlab": "b@example.com"});
    assert_eq!(sent[0].1, json!({ "emails": emails }));
    // Arguments that do not parse are not repeated either.
    let wrong = json!({"environment": "dev-1", "github": ["a@example.com"], "gitlab": ""});
    assert_eq!(s.code("identity_setup", wrong), "invalid_request");
}

#[test]
fn a_refusal_of_the_identity_is_given_without_the_addresses() {
    let s = setup();
    let command = "identity.setup";
    // The first address is the end of the second.
    let said = "cannot write b.a@example.com nor a@example.com (a@example.com)";
    s.fleet
        .world()
        .refused
        .insert(command.into(), ErrorCode::InvalidRequest);
    s.fleet.world().says.insert(command.into(), said.into());
    let args = json!({"environment": "dev-1", "github": "a@example.com",
                      "gitlab": "b.a@example.com"});
    let error = s.app.dispatch("identity_setup", args).unwrap_err();
    assert_eq!(error.code, "invalid_request");
    assert_eq!(error.message, "cannot write … nor … (…)");
    assert_eq!(error.subject, None);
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
fn the_pages_of_the_account_setup_are_opened() {
    let s = setup();
    for page in ["new-app", "device", "apps"] {
        s.run("github_page", json!({"page": page}));
    }
    let opened = s.fleet.world().opened.clone();
    assert!(opened[0].starts_with("https://github.com/settings/apps/new?"));
    assert!(opened[0].contains("&name=spillway-"), "{}", opened[0]);
    assert_eq!(
        opened[1..],
        [
            "https://github.com/login/device",
            "https://github.com/settings/apps"
        ]
    );
}

/// Levels 1 to 2, the second on validation: `demo` is private, `demo-open` is not.
const MATRIX: &str = r#"format = 1
[[levels]]
number = 1
meaning = "trivial"
[[levels]]
number = 2
meaning = "critical"
[[models]]
id = "a/paid@1"
provider = "a"
access = "subscription"
level = 1
[[models]]
id = "b/free@1"
provider = "b"
access = "free"
level = 1
private_code = true
[[models]]
id = "c/top@1"
provider = "c"
access = "subscription"
level = 2
validation = true
[[models]]
id = "c/single@1"
provider = "c"
access = "free"
level = 1
lane = "single"
[projects.demo-open]
private = false
"#;

#[test]
fn the_matrix_says_what_a_new_task_needs() {
    let setup = setup();
    std::fs::write(setup.folder.path().join("routing.toml"), MATRIX).unwrap();
    let matrix = setup.run("model_matrix", json!({}));
    let agent: Vec<(&str, bool)> = matrix["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["lane"] == "agent")
        .map(|m| {
            (
                m["id"].as_str().unwrap(),
                m["private_code"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        agent,
        [("b/free@1", true), ("a/paid@1", false), ("c/top@1", false)]
    );
    assert_eq!(matrix["public_projects"], json!(["demo-open"]));
    assert_eq!(matrix["level_5_projects"], json!([]));
    assert_eq!(
        matrix["level_5_agents"],
        json!(["project-lead", "review-release"])
    );
}

#[test]
fn a_task_that_failures_moved_up_is_approved_at_the_highest_level() {
    let setup = setup();
    std::fs::write(setup.folder.path().join("routing.toml"), MATRIX).unwrap();
    let mut task = a_task("waiting", json!("approval"));
    task["level"] = json!(1);
    let shown = json!({ "task": task });
    setup.fleet.answer("local", "task.show", shown);
    setup.fleet.answer("local", "task.approve", json!({}));
    setup.run(
        "task_approve",
        json!({"orchestrator": "local", "task": "t1"}),
    );
    let sent = setup.fleet.sent("task.approve");
    assert_eq!(sent[0].1["level"], 2);
}

#[test]
fn an_update_is_asked_only_to_a_newer_stable_version() {
    let s = setup();
    assert_eq!(
        s.run("latest_release", json!({})),
        json!({"latest": "999.0.0"})
    );
    let installed = VersionInfo::current().version;
    for version in [installed.as_str(), "0.0.1", "999.0.0-rc.1", "newest"] {
        let args = json!({"environment": "dev-1", "version": version});
        assert_eq!(s.code("environment_update", args), "update_refused");
    }
    assert!(s.fleet.sent("environment.request-update").is_empty());

    let pending = json!({"request": {"state": "pending"}});
    s.fleet
        .answer("dev-1", "environment.request-update", pending);
    let args = json!({"environment": "dev-1", "version": "999.0.0"});
    assert_eq!(
        s.run("environment_update", args.clone()),
        json!({"pending": true})
    );
    assert_eq!(
        s.fleet.sent("environment.request-update"),
        [("dev-1".into(), json!({"version": "999.0.0"}))]
    );
    s.fleet.silence("dev-1");
    assert_eq!(s.code("environment_update", args), "unreachable");
}

#[test]
fn the_defaults_are_kept_and_forget_an_environment_that_leaves() {
    let mut s = setup();
    assert!(!s.folder.path().join("ui.toml").exists());
    let chosen = json!({"orchestrator": "dev-1", "execution": "dev-1"});
    s.run("save_configuration", json!({"defaults": chosen}));
    s.restart();
    assert_eq!(s.run("configuration", json!({}))["defaults"], chosen);
    let long = json!({"defaults": {"orchestrator": "a".repeat(65)}});
    assert_eq!(s.code("save_configuration", long), "invalid_request");
}

#[test]
fn one_provider_can_be_tested_and_the_matrix_is_read_in_the_order_of_the_pick() {
    let s = setup();
    s.fleet
        .answer("dev-1", "provider.check", json!({"providers": []}));
    s.run("provider_test", json!({"provider": "example"}));
    assert!(s
        .fleet
        .sent("provider.check")
        .iter()
        .any(|(_, a)| *a == json!({"test": true, "provider": "example"})));

    let none = json!({"levels": [], "models": [], "public_projects": [],
                      "level_5_projects": [], "level_5_agents": [], "problem": null});
    assert_eq!(s.run("model_matrix", json!({})), none);
    let file = s.folder.path().join("routing.toml");
    std::fs::write(&file, "format = 9").unwrap();
    assert!(s.run("model_matrix", json!({}))["problem"].is_string());
    let model = |id: &str, access: &str| {
        format!("[[models]]\nid = \"{id}\"\nprovider = \"p\"\naccess = \"{access}\"\nlevel = 1\nvalidation = true\n")
    };
    let text = format!(
        "format = 1\n[[levels]]\nnumber = 1\nmeaning = \"trivial\"\n{}{}",
        model("paid@1", "subscription"),
        model("free@1", "free")
    );
    std::fs::write(&file, text).unwrap();
    let matrix = s.run("model_matrix", json!({}));
    assert_eq!(matrix["problem"], json!(null));
    assert_eq!(matrix["models"][0]["id"], "free@1");
    assert_eq!(matrix["models"][1]["id"], "paid@1");
}

#[test]
fn an_environment_that_gave_no_providers_is_named() {
    let s = setup();
    s.fleet
        .answer("local", "provider.check", json!({"providers": []}));
    let refused = ErrorCode::NotConfigured;
    s.fleet
        .world()
        .refused
        .insert("provider.check".into(), refused);
    assert_eq!(
        s.run("configuration", json!({}))["unanswered"],
        json!(["local", "dev-1"])
    );
    // No orchestrator is needed to know the providers.
    s.fleet.world().refused.clear();
    s.fleet.world().no_orchestrator.insert("dev-1".into());
    let one =
        json!({"providers": [{"provider": "a\u{1b}b", "configured": true, "responds": null}]});
    s.fleet.answer("dev-1", "provider.check", one);
    let read = s.run("configuration", json!({}));
    assert_eq!(read["unanswered"], json!([]));
    assert_eq!(read["providers"][0]["provider"], "a\\u{1b}b");
}

fn a_provider() -> Value {
    json!({"provider": "example", "command": ["agent", "{model}"], "test": null,
           "models": {"acme/one@1": "one"}, "quota": null, "note": null, "container": null,
           "domains": ["api.example.com"]})
}

#[test]
fn a_provider_is_previewed_then_saved_with_exactly_what_was_given() {
    let s = setup();
    let answer = |written: bool| {
        json!({"written": written, "file": "/f", "section": "[providers.example]\nx\u{1b} = 1\n",
               "egress_file": "/e", "domains_added": [], "egress": null})
    };
    s.fleet.answer("local", "provider.set", answer(false));
    let args =
        |write: bool| json!({"environment": "local", "wanted": a_provider(), "write": write});
    let preview = s.run("provider_save", args(false));
    assert_eq!(preview["section"], "[providers.example]\nx\\u{1b} = 1\n");
    // An environment that says it only previewed did not save.
    assert_ne!(s.code("provider_save", args(true)), "");
    s.fleet.answer("local", "provider.set", answer(true));
    s.run("provider_save", args(true));
    let mut sent = a_provider();
    sent["dry_run"] = json!(false);
    assert_eq!(s.fleet.sent("provider.set").last().unwrap().1, sent);
}

#[test]
fn a_key_is_sent_to_this_workstation_only_and_never_said_back() {
    let s = setup();
    s.fleet
        .answer("local", "provider.set-key", json!({"key_file": "/k"}));
    let key = |environment: &str| json!({"environment": environment, "provider": "example", "key": "k-1"});
    assert_eq!(s.run("provider_key", key("local")), Value::Null);
    let sent = json!({"provider": "example", "key": "k-1"});
    assert_eq!(s.fleet.sent("provider.set-key"), [("local".into(), sent)]);
    assert_eq!(s.code("provider_key", key("dev-1")), "not_permitted");
    assert_eq!(s.fleet.sent("provider.set-key").len(), 1);
    let wrong = json!({"environment": "local", "provider": "example", "key": {"k-1": 1}});
    let error = s.app.dispatch("provider_key", wrong).unwrap_err();
    assert!(!format!("{error:?}").contains("k-1"));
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

/// `workspace.up` of `demo`, covering one script.
fn to_approve(script: &str) -> Reviewed {
    Reviewed {
        project: "demo".into(),
        command: "workspace.up".into(),
        argv: vec!["sh".into(), "up.sh".into()],
        files: vec![CoveredFile {
            content: Some(script.into()),
            ..CoveredFile::new("up.sh", Some(hex(script.as_bytes())))
        }],
        workspaces: vec!["demo-feat".into()],
    }
}

fn waits(setup: &Setup, environment: &str, commands: &[Reviewed]) {
    let review = json!({"commands": commands, "skipped": []});
    setup.fleet.answer(environment, "project.review", review);
}

/// What the view sends back of what it showed.
fn chosen(shown: &Value) -> Value {
    let one = |i: &Value| {
        json!({"environment": i["environment"], "project": i["project"],
               "command": i["command"], "fingerprint": i["fingerprint"]})
    };
    shown["items"].as_array().unwrap().iter().map(one).collect()
}

fn accept(setup: &Setup) {
    for name in ["local", "dev-1"] {
        let done = json!({"approved": true});
        setup.fleet.answer(name, "project.approve", done);
    }
}

#[test]
fn what_waits_is_shown_with_its_files_and_approved_as_shown() {
    let setup = setup();
    accept(&setup);
    let mut lying = json!(to_approve("up\u{202e}\u{2063}\n"));
    lying["fingerprint"] = json!("0".repeat(64));
    let review = json!({"commands": [lying], "skipped": [
        {"project": "other", "workspace": null, "message": "no definition"}]});
    setup.fleet.answer("dev-1", "project.review", review);
    let shown = setup.run("approvals", json!({}));
    // `local` does not know the command: an older environment.
    assert_eq!(shown["missing"], json!(["local"]));
    assert_eq!(shown["skipped"][0]["project"], "other");
    let item = &shown["items"][0];
    let fingerprint = to_approve("up\u{202e}\u{2063}\n").fingerprint();
    assert_eq!(item["fingerprint"], json!(fingerprint));
    let file = &item["files"][0];
    assert_eq!(file["state"], "unknown");
    let line = json!([{"kind": "same", "text": "up\\u{202e}\\u{2063}"}]);
    assert_eq!(file["lines"], line, "nothing hidden");

    let args = json!({"commands": chosen(&shown), "passphrase": "x"});
    let done = setup.run("approve", args);
    assert_eq!(done, json!({"approved": chosen(&shown), "failed": []}));
    let world = setup.fleet.world();
    let (environment, program, how, args) = &world.operator[0];
    assert_eq!(
        (environment.as_str(), *program, how.as_str()),
        ("dev-1", Program::Env, "passphrase")
    );
    assert_eq!(world.operator.len(), 1);
    // The hashes stand for the contents.
    let bare = to_approve("up\u{202e}\u{2063}\n").without_contents();
    assert_eq!(args["commands"], json!([bare]));
    assert!(!world.sent.iter().any(|(_, c, _)| c == "project.approve"));
}

#[test]
fn the_changes_since_the_last_approval_are_shown() {
    let mut setup = setup();
    accept(&setup);
    waits(&setup, "local", &[to_approve("a\nb\n")]);
    let shown = setup.run("approvals", json!({}));
    // This workstation has one account: no key.
    setup.run("approve", json!({"commands": chosen(&shown)}));
    assert_eq!(setup.fleet.sent("project.approve").len(), 1);
    assert!(setup.fleet.world().operator.is_empty());

    setup.restart();
    let mut next = to_approve("a\nc\n");
    next.argv.push("--now".into());
    waits(&setup, "local", &[next]);
    let shown = setup.run("approvals", json!({}));
    let item = &shown["items"][0];
    assert_eq!(item["argv_before"], json!(["sh", "up.sh"]));
    let file = &item["files"][0];
    assert_eq!(
        (&file["state"], &file["compared"]),
        (&json!("changed"), &json!(true))
    );
    assert_eq!(
        file["lines"],
        json!([{"kind": "same", "text": "a"}, {"kind": "removed", "text": "b"},
               {"kind": "added", "text": "c"}])
    );
}

#[test]
fn nothing_is_approved_when_anything_changed_since_it_was_shown() {
    let setup = setup();
    accept(&setup);
    waits(&setup, "local", &[to_approve("a")]);
    waits(&setup, "dev-1", &[to_approve("a")]);
    let approve = |shown: &Value| {
        setup.code(
            "approve",
            json!({"commands": chosen(shown), "passphrase": "x"}),
        )
    };
    let shown = setup.run("approvals", json!({}));
    waits(&setup, "dev-1", &[to_approve("b")]);
    assert_eq!(approve(&shown), "review_changed");
    // What was not shown is not approved, even when it waits.
    let mut forged = shown.clone();
    forged["items"][0]["fingerprint"] = json!(to_approve("b").fingerprint());
    assert_eq!(approve(&forged), "review_changed");
    assert_eq!(approve(&json!({"items": []})), "invalid_request");
    assert!(setup.fleet.sent("project.approve").is_empty());
    assert!(setup.fleet.world().operator.is_empty());
}

#[test]
fn a_file_whose_content_is_withheld_cannot_be_approved() {
    let setup = setup();
    waits(&setup, "dev-1", &[to_approve("a").without_contents()]);
    let shown = setup.run("approvals", json!({}));
    assert_eq!(shown["items"], json!([]));
    assert_eq!(shown["skipped"][0]["environment"], "dev-1");
    // A file that is not text: said, with its hash.
    let mut binary = to_approve("a").without_contents();
    binary.files[0].omitted = Some(Omitted::Binary);
    let hash = binary.files[0].sha256.clone();
    waits(&setup, "dev-1", &[binary]);
    let file = setup.run("approvals", json!({}))["items"][0]["files"][0].clone();
    assert_eq!(
        (&file["omitted"], &file["sha256"]),
        (&json!("binary"), &json!(hash))
    );
    // A content that is not that of its hash: the whole answer is refused.
    let mut forged = to_approve("a");
    forged.files[0].content = Some("b".into());
    waits(&setup, "dev-1", &[forged]);
    let shown = setup.run("approvals", json!({}));
    assert_eq!(shown["missing"], json!(["local", "dev-1"]));
}

#[test]
fn a_batch_says_what_each_environment_answered() {
    let setup = setup();
    accept(&setup);
    waits(&setup, "local", &[to_approve("a")]);
    waits(&setup, "dev-1", &[to_approve("a")]);
    let shown = setup.run("approvals", json!({}));
    let commands = chosen(&shown);
    let without = json!({ "commands": commands });
    assert_eq!(
        setup.code("approve", without.clone()),
        "passphrase_required"
    );
    assert!(setup.fleet.sent("project.approve").is_empty());

    setup.fleet.world().closed.insert("dev-1".into());
    let args = json!({"commands": commands, "passphrase": "x"});
    let done = setup.run("approve", args.clone());
    assert_eq!(done["approved"], json!([commands[0]]));
    assert_eq!(done["failed"][0]["environment"], "dev-1");
    assert_eq!(done["failed"][0]["code"], "operator_key");

    // With ssh-agent, nothing is asked.
    setup.fleet.world().closed.clear();
    let saved = setup.run("save_configuration", json!({"ssh_agent": true}));
    assert_eq!(saved["ssh_agent"], true);
    let done = setup.run("approve", without);
    assert_eq!(done["failed"], json!([]));
    assert_eq!(setup.fleet.world().operator[0].2, "agent");
}

#[test]
fn a_refused_passphrase_is_said_as_such_and_never_kept() {
    let setup = setup();
    accept(&setup);
    waits(&setup, "dev-1", &[to_approve("a")]);
    let shown = setup.run("approvals", json!({}));
    setup.fleet.world().wrong_passphrase = true;
    let args = json!({"commands": chosen(&shown), "passphrase": "s3cret-words"});
    let refused = setup.app.dispatch("approve", args).unwrap_err();
    assert_eq!(refused.code, "passphrase_refused");
    assert!(!refused.message.contains("s3cret"));
    for file in ["state/ui.sqlite", "state/errors.log", "ui.toml"] {
        let bytes = std::fs::read(setup.folder.path().join(file)).unwrap_or_default();
        assert!(!bytes.windows(6).any(|w| w == b"s3cret"), "{file}");
    }
}

#[test]
fn what_waits_needs_attention_until_it_is_approved() {
    let setup = setup();
    waits(&setup, "local", &[]);
    waits(&setup, "dev-1", &[to_approve("a")]);
    let read = setup.run("attention", json!({}));
    let found: Vec<&Value> = read
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["type"] == "commands")
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["environment"], "dev-1");
    assert_eq!(
        found[0]["commands"],
        json!([{"project": "demo", "command": "workspace.up"}])
    );
    let environments = setup.run("list_environments", json!({}));
    assert_eq!(environments[0]["approvals"], json!([]));
    let waiting = &environments[1]["approvals"][0];
    assert_eq!(waiting["workspaces"], json!(["demo-feat"]));
}

#[test]
fn a_command_to_approve_is_told_once_without_saying_which() {
    let mut setup = setup();
    waits(&setup, "local", &[]);
    waits(&setup, "dev-1", &[]);
    setup.app.watch(false).unwrap();
    let tells = |setup: &mut Setup, commands: &[Reviewed]| {
        waits(setup, "dev-1", commands);
        setup.restart();
        setup.app.watch(false).unwrap().alerts
    };
    let other = Reviewed {
        command: "workspace.down".into(),
        ..to_approve("b")
    };
    let said = tells(&mut setup, &[to_approve("a"), other.clone()]);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].title, "Des commandes attendent votre accord");
    assert_eq!(said[0].body, "Environnement dev-1");
    // One of the two is approved, then the script of the other changes.
    assert_eq!(tells(&mut setup, std::slice::from_ref(&other)), []);
    let changed = Reviewed {
        command: other.command,
        ..to_approve("c")
    };
    let said = tells(&mut setup, std::slice::from_ref(&changed));
    assert_eq!(said[0].title, "Une commande attend votre accord");
    // Turned off.
    let mut on = setup.run("configuration", json!({}))["notifications"].clone();
    on["commands"] = json!(false);
    setup.run("save_configuration", json!({ "notifications": on }));
    assert_eq!(tells(&mut setup, &[to_approve("d")]), []);
}

/// What `trust.*` answers.
fn trusted(repositories: &[&str]) -> Value {
    json!({"repositories": repositories, "source": "operator", "shared": true, "problem": null})
}

#[test]
fn the_trusted_repositories_are_shown_beside_the_clones_and_the_mode_of_their_agents() {
    let setup = setup();
    let args = json!({"environment": "dev-1"});
    // An environment that does not know the command says so: nothing is guessed.
    assert_ne!(setup.code("trusted_repositories", args.clone()), "");
    let mut list = trusted(&["github.com/acme/old\u{1b}[2J"]);
    list["problem"] = json!("not\u{1b}[2J readable");
    setup.fleet.answer("dev-1", "trust.list", list);
    let mut clone = sample()["repositories"][0].clone();
    clone["project"] = json!("demo");
    clone["forge"] = json!("github.com");
    clone["remote"] = json!("github/acme/demo");
    let clones = json!({"repositories": [clone]});
    setup.fleet.answer("dev-1", "repo.list", clones);

    let shown = setup.run("trusted_repositories", args.clone());
    assert!(!shown.to_string().contains("\\u001b"), "{shown}");
    let demo = json!({"repository": "github.com/acme/demo", "project": "demo", "trusted": false,
                      "mode": null});
    assert_eq!(shown["repositories"][0], demo);
    assert_eq!(shown["repositories"][1]["project"], Value::Null);
    assert_eq!(shown["repositories"][1]["trusted"], true);

    let definition = json!({"project": "demo", "base": "main", "definition": "[agents]\nisolation = \"sandbox\"\n"});
    setup
        .fleet
        .answer("dev-1", "project.definition", definition);
    let shown = setup.run("trusted_repositories", args.clone());
    assert_eq!(shown["repositories"][0]["mode"], "sandbox", "{shown}");

    setup.fleet.silence("dev-1");
    assert_eq!(setup.code("trusted_repositories", args), "unreachable");
}

#[test]
fn a_repository_is_trusted_under_the_operator_account_and_the_journal_says_so() {
    let setup = setup();
    let repository = "github.com/acme/demo";
    let change = |environment: &str, trusted: bool, passphrase: Option<&str>| {
        json!({"environment": environment, "repository": repository, "trusted": trusted,
               "passphrase": passphrase})
    };
    setup
        .fleet
        .answer("dev-1", "trust.add", trusted(&[repository]));
    assert_eq!(
        setup.code("trust_change", change("dev-1", true, None)),
        "passphrase_required"
    );
    setup.fleet.world().wrong_passphrase = true;
    assert_eq!(
        setup.code("trust_change", change("dev-1", true, Some("no"))),
        "passphrase_refused"
    );
    setup.fleet.world().wrong_passphrase = false;
    let events = || setup.run("journal", json!({})).to_string();
    assert!(!events().contains("repository-trusted"));

    setup.run("trust_change", change("dev-1", true, Some("x")));
    {
        let world = setup.fleet.world();
        let (environment, program, _, args) = &world.operator[0];
        assert_eq!(
            (environment.as_str(), *program, world.operator.len()),
            ("dev-1", Program::Env, 1)
        );
        assert_eq!(args, &json!({"repository": repository}));
        assert!(!world.sent.iter().any(|(_, c, _)| c == "trust.add"));
    }
    assert!(events().contains("repository-trusted"), "{}", events());

    // An answer that does not say what was asked is not a success.
    setup
        .fleet
        .answer("dev-1", "trust.remove", trusted(&[repository]));
    setup.code("trust_change", change("dev-1", false, Some("x")));
    assert!(!events().contains("repository-untrusted"));

    // This workstation has one account: no key.
    setup.fleet.answer("local", "trust.remove", trusted(&[]));
    setup.run("trust_change", change("local", false, None));
    assert_eq!(setup.fleet.sent("trust.remove").len(), 1);
    assert!(events().contains("repository-untrusted"));
}

#[test]
fn a_rule_is_turned_on_with_the_operator_key_and_off_without() {
    let setup = setup();
    for name in ["local", "dev-1"] {
        setup.fleet.answer(name, "rule.enable", json!({}));
    }
    let args = |orchestrator: &str, enabled: bool| {
        json!({"orchestrator": orchestrator, "project": "demo", "rule": "r",
               "environment": "dev-1", "enabled": enabled})
    };
    assert_eq!(
        setup.code("rule_enable", args("dev-1", true)),
        "passphrase_required"
    );
    let mut with = args("dev-1", true);
    with["passphrase"] = json!("x");
    setup.run("rule_enable", with);
    setup.run("rule_enable", args("dev-1", false));
    setup.run("rule_enable", args("local", true));
    let world = setup.fleet.world();
    assert_eq!(world.operator.len(), 1);
    assert_eq!(world.operator[0].1, Program::Orchestrator);
    drop(world);
    let sent = setup.fleet.sent("rule.enable");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1["enabled"], false);
    assert_eq!(sent[1].0, "local");
}

#[test]
fn a_level_is_approved_with_the_operator_key_on_a_remote_orchestrator_only() {
    let setup = setup();
    for name in ["local", "dev-1"] {
        let shown = json!({"task": a_task("waiting", json!("approval"))});
        setup.fleet.answer(name, "task.show", shown);
        setup.fleet.answer(name, "task.approve", json!({}));
    }
    let level = a_task("waiting", json!("approval"))["level"].clone();
    let args = json!({"orchestrator": "dev-1", "task": "t1", "repository": "acme/demo"});
    assert_eq!(
        setup.code("task_approve", args.clone()),
        "passphrase_required"
    );
    let mut with = args;
    with["passphrase"] = json!("x");
    let mut unnamed = with.clone();
    unnamed["repository"] = Value::Null;
    assert_eq!(setup.code("task_approve", unnamed), "invalid_request");
    assert!(setup.fleet.world().operator.is_empty());

    setup.run("task_approve", with);
    let approval = json!({"task": "t1", "level": level, "by": "operator", "repo": "acme/demo"});
    let world = setup.fleet.world();
    assert_eq!(world.operator.len(), 1);
    let (environment, program, _, sent) = &world.operator[0];
    assert_eq!(
        (environment.as_str(), program),
        ("dev-1", &Program::Orchestrator)
    );
    assert_eq!(sent, &approval);
    drop(world);
    assert!(setup.fleet.sent("task.approve").is_empty());

    // This workstation has one account: no key, and the orchestrator knows the repository.
    setup.run(
        "task_approve",
        json!({"orchestrator": "local", "task": "t1"}),
    );
    let sent = setup.fleet.sent("task.approve");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].1,
        json!({"task": "t1", "level": level, "by": "operator"})
    );
}

#[test]
fn a_page_of_github_is_opened_by_its_name_only() {
    let s = setup();
    s.run(
        "github_page",
        json!({"page": "deploy-key", "repository": "acme/demo"}),
    );
    s.run("github_page", json!({"page": "ssh-key"}));
    s.run("github_page", json!({"page": "installations"}));
    let opened = [
        "https://github.com/acme/demo/settings/keys/new",
        "https://github.com/settings/ssh/new",
        "https://github.com/settings/installations",
    ];
    assert_eq!(s.fleet.world().opened, opened);
    for args in [
        json!({"page": "deploy-key"}),
        json!({"page": "deploy-key", "repository": "../x"}),
        json!({"page": "deploy-key", "repository": "acme/demo?x"}),
        json!({"page": "ssh-key", "repository": "acme/demo"}),
        json!({"page": "https://example.com"}),
    ] {
        assert_eq!(s.code("github_page", args), "invalid_request");
    }
    assert_eq!(s.fleet.world().opened.len(), opened.len());
}

/// `demo`, without a group, cloned on these environments, which can all move it.
fn cloned_on(fleet: &Fake, names: &[&str]) {
    let clone = json!({
        "project": "demo", "forge": "github.com", "dir": "/r", "remote": "github/acme/demo",
        "default_branch": "main", "key": {"fingerprint": null}, "has_up_command": true,
        "min_version": null, "last_fetch": null,
    });
    for name in names {
        fleet.answer(name, "repo.list", json!({"repositories": [clone]}));
        fleet.answer(name, "workspace.list", json!({"workspaces": []}));
        fleet.answer(name, "status", json!({"projects": []}));
        fleet.answer(name, "repo.move", json!({}));
    }
}

#[test]
fn every_environment_is_asked_to_move_back_and_those_that_cannot_are_named() {
    let s = setup();
    let like_dev: Vec<(String, Value)> = {
        let world = s.fleet.world();
        let of = world.answers.iter().filter(|((on, _), _)| on == "dev-1");
        of.map(|((_, command), data)| (command.clone(), data.clone()))
            .collect()
    };
    for name in ["dev-2", "dev-3"] {
        s.fleet.world().more.push(name.into());
        for (command, data) in &like_dev {
            s.fleet.answer(name, command, data.clone());
        }
    }
    cloned_on(&s.fleet, &["local", "dev-1", "dev-2", "dev-3"]);
    let to = json!({"project": "demo", "group": "shop"});
    s.run("project_regroup", to.clone());
    let order: Vec<String> = s
        .fleet
        .sent("repo.move")
        .into_iter()
        .map(|(on, _)| on)
        .collect();
    assert_eq!(order.len(), 4);

    // The last one refuses; the first and the third cannot come back, the second can.
    let refusing = (order[3].clone(), "repo.move".to_string());
    s.fleet.world().answers.remove(&refusing);
    let stuck = [order[0].clone(), order[2].clone()];
    s.fleet.world().stuck.extend(stuck.clone());
    let error = s.app.dispatch("project_regroup", to).unwrap_err();
    assert_eq!(error.code, "half_moved");
    assert_eq!(error.subject, Some(stuck.join(", ")));
    let back = json!({"project": "shop/demo", "group": null});
    let sent = s.fleet.sent("repo.move");
    let asked: Vec<&String> = sent
        .iter()
        .filter(|(_, args)| *args == back)
        .map(|(on, _)| on)
        .collect();
    assert_eq!(asked, [&order[0], &order[1], &order[2]]);
}

#[test]
fn a_project_changes_group_everywhere_or_nowhere() {
    let s = setup();
    cloned_on(&s.fleet, &["local", "dev-1"]);
    let to = |group: Value| json!({"project": "demo", "group": group});
    s.run("project_regroup", to(json!("shop")));
    let sent = s.fleet.sent("repo.move");
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|(_, args)| *args == to(json!("shop"))));
    // Already there, or unknown: nothing is sent.
    s.run("project_regroup", to(Value::Null));
    let unknown = json!({"project": "other", "group": "shop"});
    assert_eq!(s.code("project_regroup", unknown), "invalid_request");
    assert_eq!(s.fleet.sent("repo.move").len(), 2);

    // The second environment refuses: the first is moved back.
    let before = s.fleet.sent("repo.move").len();
    let last = sent[1].0.clone();
    let key = (last.clone(), "repo.move".to_string());
    s.fleet.world().answers.remove(&key);
    assert_eq!(
        s.code("project_regroup", to(json!("shop"))),
        "unknown_command"
    );
    let sent = s.fleet.sent("repo.move");
    let back = json!({"project": "shop/demo", "group": null});
    assert_eq!(sent[before + 2], (sent[before].0.clone(), back));
    s.fleet.answer(&last, "repo.move", json!({}));

    let count = s.fleet.sent("repo.move").len();
    s.fleet.answer(
        "dev-1",
        "status",
        json!({"state": "running", "projects": [{"project": "demo"}]}),
    );
    let managed = s
        .app
        .dispatch("project_regroup", to(json!("shop")))
        .unwrap_err();
    assert_eq!(managed.code, "project_managed");
    assert_eq!(managed.subject.as_deref(), Some("dev-1"));
    // In a group, the orchestrator still names it without the group.
    let mut clone =
        s.fleet.world().answers[&("local".to_string(), "repo.list".to_string())].clone();
    clone["repositories"][0]["project"] = json!("shop/demo");
    s.fleet.answer("local", "repo.list", clone);
    let out = json!({"project": "shop/demo", "group": null});
    assert_eq!(s.code("project_regroup", out), "project_managed");
    cloned_on(&s.fleet, &["local"]);

    s.fleet.answer("dev-1", "status", json!({"projects": []}));
    let mut workspace = sample()["workspaces"][0].clone();
    workspace["project"] = json!("demo");
    s.fleet.answer(
        "dev-1",
        "workspace.list",
        json!({"workspaces": [workspace]}),
    );
    assert_eq!(s.code("project_regroup", to(json!("shop"))), "repo_in_use");
    s.fleet.silence("dev-1");
    assert_ne!(s.code("project_regroup", to(json!("shop"))), "repo_in_use");
    assert_eq!(s.fleet.sent("repo.move").len(), count);
}

fn save(name: &str, context: Value, create: bool) -> Value {
    json!({"name": name, "description": " Site and API ", "context": context, "create": create})
}

fn saved(removed_key: Value) -> Value {
    let mut group = shop(CONTEXT, "2026-12-26T10:00:00Z");
    group["removed_key"] = removed_key;
    group
}

#[test]
fn a_group_is_written_on_every_environment_and_each_says_how_it_went() {
    let s = setup();
    s.fleet.answer("local", "group.list", json!({"groups": []}));
    s.fleet
        .answer("local", "group.set", saved(json!("SHA256:old")));
    // `dev-1` has an older `spillway-env`.
    let done = s.run("group_save", save("shop", json!("acme/context"), true));
    assert_eq!(
        done[0],
        json!({"environment": "local", "error": null, "removed_key": "SHA256:old"})
    );
    assert_eq!(done[1]["environment"], "dev-1");
    assert_eq!(done[1]["error"]["code"], "unknown_command");
    let sent = json!({"name": "shop", "description": "Site and API",
                      "context": "https://github.com/acme/context"});
    assert_eq!(s.fleet.sent("group.set").len(), 2);
    assert!(s.fleet.sent("group.set").iter().all(|(_, a)| *a == sent));

    s.fleet.silence("dev-1");
    let done = s.run("group_save", save("other", Value::Null, true));
    assert_eq!(done[1]["error"]["code"], "unreachable");
    let last = s.fleet.sent("group.set").pop().unwrap();
    assert_eq!(
        (last.0.as_str(), &last.1["context"]),
        ("local", &Value::Null)
    );

    s.fleet.silence("local");
    assert_eq!(
        s.code("group_save", save("third", Value::Null, true)),
        "unreachable"
    );
}

#[test]
fn a_taken_name_or_a_wrong_value_writes_nothing() {
    let s = setup();
    let listed = json!({"groups": [shop(CONTEXT, "2026-12-26T10:00:00Z")]});
    s.fleet.answer("dev-1", "group.list", listed);
    let mut root = sample()["workspaces"][0].clone();
    root["project"] = json!("demo");
    s.fleet
        .answer("dev-1", "workspace.list", json!({"workspaces": [root]}));
    for (args, code) in [
        (save("shop", Value::Null, true), "name_taken"),
        (save("demo", Value::Null, true), "name_taken"),
        (save("My Shop", Value::Null, true), "invalid_request"),
        (save("missing", Value::Null, false), "invalid_request"),
        (
            save("new", json!("https://evil.example/a/b"), true),
            "invalid_request",
        ),
    ] {
        assert_eq!(s.code("group_save", args.clone()), code, "{args}");
    }
    assert!(s.fleet.sent("group.set").is_empty());
}

#[test]
fn a_context_is_cloned_once_its_key_is_accepted() {
    let s = setup();
    let listed = json!({"groups": [shop(CONTEXT, "2026-12-26T10:00:00Z")]});
    s.fleet.answer("dev-1", "group.list", listed);
    s.fleet.answer("dev-1", "repo.prepare", accepted_key(false));
    s.fleet.answer("dev-1", "group.sync", json!({}));
    let key = s.run("group_sync", sync_context());
    assert_eq!(
        key["page"],
        "https://github.com/acme/context/settings/keys/new"
    );
    assert_eq!(key["public_key"], "ssh-ed25519 AAAA");
    assert!(s.fleet.sent("group.sync").is_empty());

    s.fleet.answer("dev-1", "repo.prepare", accepted_key(true));
    assert_eq!(s.run("group_sync", sync_context()), Value::Null);
    let url = "https://github.com/acme/context";
    assert_eq!(
        s.fleet.sent("group.sync"),
        [("dev-1".into(), json!({"name": "shop", "context": url}))]
    );
}

#[test]
fn a_context_that_an_environment_contradicts_is_never_fetched() {
    let s = setup();
    let listed = json!({"groups": [shop(CONTEXT, "2026-12-26T10:00:00Z")]});
    s.fleet.answer("local", "group.list", listed);
    let forged = json!({"groups": [shop("github/evil/context", "2999-01-01T00:00:00Z")]});
    s.fleet.answer("dev-1", "group.list", forged);
    let known = s.run("groups", json!({}));
    assert_eq!(known[0]["values"].as_array().unwrap().len(), 2);
    for repository in [CONTEXT, "github/evil/context"] {
        let args = json!({"environment": "dev-1", "group": "shop", "context": repository});
        assert_eq!(s.code("group_sync", args), "values_differ");
    }
    assert!(s.fleet.sent("repo.prepare").is_empty());
    assert!(s.fleet.sent("group.sync").is_empty());
}

#[test]
fn only_an_unknown_command_makes_an_environment_too_old_for_the_groups() {
    for (code, state) in [
        (None, "outdated"),
        (Some(ErrorCode::RuntimeError), "unknown"),
    ] {
        let s = setup();
        let mut workspace = sample()["workspaces"][0].clone();
        workspace["project"] = json!("shop/api");
        let listed = json!({"workspaces": [workspace]});
        s.fleet.answer("dev-1", "workspace.list", listed);
        // Without an answer, the made-up fleet refuses with `unknown_command`.
        if let Some(code) = code {
            s.fleet.world().refused.insert("group.list".into(), code);
        }
        let known = s.run("groups", json!({}));
        let all = known.as_array().unwrap();
        let shop = all.iter().find(|g| g["name"] == "shop").unwrap();
        assert_eq!(shop["places"][1]["state"], state);
    }
}

#[test]
fn a_mode_is_asked_of_a_repository_and_among_the_delivered_ones_only() {
    let s = setup();
    for repository in ["demo", "acme/demo/../x", "-x/demo"] {
        let of = json!({ "repository": repository });
        assert_eq!(s.code("agent_mode", of), "invalid_request", "{repository}");
    }
    let to = json!({"repository": "acme/demo", "isolation": "vm"});
    assert_eq!(s.code("agent_mode_change", to), "invalid_request");
}

#[test]
fn the_agents_are_changed_for_a_repository_only() {
    let s = setup();
    for repository in ["demo", "acme/demo/../x", "-x/demo"] {
        for (command, mut args) in [
            ("agent_choices", json!({})),
            ("agent_choices_change", json!({"active": {"fixer": false}})),
            ("agent_text", json!({"agent": "fixer"})),
            (
                "agent_text_change",
                json!({"agent": "fixer", "content": "x"}),
            ),
        ] {
            args["repository"] = repository.into();
            assert_eq!(
                s.code(command, args),
                "invalid_request",
                "{command} {repository}"
            );
        }
    }
}

#[test]
fn what_is_about_to_be_published_is_shown_first() {
    let setup = setup();
    let accepted = "a".repeat(40);
    let mut task = a_task("review", json!("publication"));
    task["environment"] = json!("dev-1");
    task["project"] = json!("demo");
    task["branch"] = json!("task/20261223-abc");
    task["workspace"] = json!("demo-abc");
    task["accepted"] = json!(accepted);
    setup
        .fleet
        .answer("dev-1", "task.show", json!({ "task": task }));
    let repository = |remote: &str| {
        json!({"repositories": [{"project": "shop/demo", "forge": "github.com", "dir": "/r",
            "remote": remote, "default_branch": "develop", "key": {"fingerprint": "SHA256:x"},
            "has_up_command": false, "min_version": null, "last_fetch": null}]})
    };
    let changes = |commit: &str| {
        json!({"slug": "demo-abc", "commit": commit, "clean": true, "commits": 3, "files": [
            {"path": "a", "added": 4, "removed": 1}, {"path": "img", "added": null, "removed": null}]})
    };
    let of = json!({"orchestrator": "dev-1", "task": "t1"});
    setup
        .fleet
        .answer("dev-1", "repo.list", repository("github/acme/demo"));
    setup
        .fleet
        .answer("dev-1", "workspace.changes", changes(&accepted));
    let mut recap = setup.run("task_publication_recap", of.clone());
    // Asked of GitHub, which this test does not reach.
    recap.as_object_mut().unwrap().remove("public");
    // Depends on the machine: `publication.rs` checks it.
    recap.as_object_mut().unwrap().remove("release_key");
    let expected = json!({"repository": "acme/demo", "base": "develop",
        "branch": "task/20261223-abc", "commit": accepted, "commits": 3, "files": 2,
        "added": 4, "removed": 1});
    assert_eq!(recap, expected);

    // The counts would be those of other work than what was reviewed.
    setup
        .fleet
        .answer("dev-1", "workspace.changes", changes(&"b".repeat(40)));
    let recap = setup.run("task_publication_recap", of.clone());
    assert_eq!(
        (&recap["commits"], &recap["files"]),
        (&Value::Null, &Value::Null)
    );

    setup
        .fleet
        .answer("dev-1", "repo.list", repository("gitlab/acme/demo"));
    assert_eq!(setup.code("task_publication_recap", of), "not_on_github");
}

#[test]
fn a_page_of_the_documentation_is_opened_by_its_name() {
    let s = setup();
    let page = json!({"language": "fr", "page": "guide/github", "part": "créer-votre-app"});
    s.run("documentation_open", page);
    let opened = s.fleet.world().opened.clone();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].starts_with("https://"));
    assert!(opened[0].ends_with("/fr/guide/github.html#cr%C3%A9er-votre-app"));
    for refused in [
        json!({"language": "fr", "page": "https://example.com"}),
        json!({"language": "fr", "page": "install", "url": "https://example.com"}),
    ] {
        assert_eq!(s.code("documentation_open", refused), "invalid_request");
    }
    assert_eq!(s.fleet.world().opened.len(), 1);
}

/// What the workstation's orchestrator says of itself, and the roles of the workstation.
fn workstation(setup: &Setup, state: &str, roles: Value) {
    let mut status = status_of(&[]);
    status["state"] = json!(state);
    setup.fleet.answer("local", "status", status);
    let mut info = sample()["info"].clone();
    info["roles"] = roles;
    setup.fleet.answer("local", "environment.info", info);
}

/// Whether the application says that the orchestrator of the workstation is its own.
fn own(setup: &Setup) -> Value {
    setup.app.dispatch("orchestrators", json!({})).unwrap()[0]["own"].clone()
}

#[cfg(unix)]
#[test]
fn the_orchestrator_of_the_workstation_runs_as_long_as_the_application() {
    let setup = setup();
    let ended = setup.folder.path().join("ended");
    // It says that it runs once started, and ends when its input closes.
    let script = format!("cat; touch '{}'", ended.display());
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    setup.fleet.world().orchestrator = Some(Box::leak(script.into_boxed_str()));
    let fleet = setup.fleet.clone();
    let mut running = status_of(&[]);
    running["state"] = json!("running");
    let later = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        fleet.answer("local", "status", running);
    });
    setup.run("orchestrator_start", json!({}));
    later.join().unwrap();
    assert_eq!(own(&setup), true);
    // It had the role: nothing was asked.
    assert!(setup.fleet.sent("environment.request-roles").is_empty());

    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    setup.run("orchestrator_stop", json!({}));
    assert!(ended.exists());
    assert_eq!(own(&setup), false);
}

/// A task of the workstation's orchestrator, whose agent works in `slug` on `environment`.
fn at_work(environment: &str, slug: &str, state: &str) -> Value {
    let mut task = a_task(state, Value::Null);
    task["id"] = json!(slug);
    task["title"] = json!(format!("Title of {slug}"));
    task["environment"] = json!(environment);
    task["workspace"] = json!(slug);
    task["review"] = Value::Null;
    task
}

#[test]
fn quitting_names_the_agents_that_would_go_on_alone_and_stops_them() {
    let setup = setup();
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    let mut reviewed = at_work("local", "reviewed", "review");
    reviewed["review"] =
        json!({"reviewer": "m", "state": "running", "remarks": [], "workspace": "reviewed"});
    let tasks = json!({"tasks": [
        at_work("local", "author", "running"),
        reviewed,
        // Its environment looks after it, and this one has no agent.
        at_work("dev-1", "elsewhere", "running"),
        at_work("local", "waits", "waiting"),
    ]});
    setup.fleet.answer("local", "task.list", tasks);
    let session = |state: &str| {
        let session = json!({"slug": "author", "state": state});
        setup.fleet.answer("local", "agent.show", session);
    };
    // The state of a task may be older than the end of its session.
    session("exited");
    assert!(setup.app.left_alone().is_empty());
    session("running");
    assert_eq!(
        setup.app.left_alone(),
        ["Title of author", "Title of reviewed"]
    );

    setup.fleet.answer("local", "agent.stop", json!({}));
    setup.app.stop_agents().unwrap();
    let stopped = ["author", "reviewed"].map(|slug| ("local".to_string(), json!({ "slug": slug })));
    assert_eq!(setup.fleet.sent("agent.stop"), stopped);

    let refused = ErrorCode::RuntimeError;
    setup
        .fleet
        .world()
        .refused
        .insert("agent.stop".into(), refused);
    assert_eq!(setup.app.stop_agents().unwrap_err().code, refused.as_str());

    // Its workspace went away meanwhile: nothing is left to stop.
    let gone = ErrorCode::UnknownWorkspace;
    setup
        .fleet
        .world()
        .refused
        .insert("agent.stop".into(), gone);
    setup.app.stop_agents().unwrap();

    // One that runs in a terminal goes on without the application, and looks after them.
    workstation(&setup, "running", json!(["sensei", "dev", "orchestrator"]));
    assert!(setup.app.left_alone().is_empty());
}

#[cfg(unix)]
#[test]
fn quitting_asks_for_every_task_under_way_even_before_its_agent_starts() {
    let setup = setup();
    let started = |setup: &Setup| {
        let mut status = status_of(&["demo", "halted"]);
        status["projects"][1]["stopped_at"] = json!("2026-12-23T00:00:00Z");
        setup.fleet.answer("local", "status", status);
    };
    let task = |name: &str, state: &str, reason: Value| {
        let mut task = at_work("automatic", name, state);
        task["workspace"] = Value::Null;
        task["waiting_reason"] = reason;
        task
    };
    let mut halted = task("halted", "waiting", Value::Null);
    halted["project"] = json!("halted");
    let tasks = json!({"tasks": [
        task("queued", "waiting", Value::Null),
        task("limited", "waiting", json!("limit")),
        at_work("local", "starting", "running"),
        at_work("dev-1", "elsewhere", "running"),
        task("in-review", "review", Value::Null),
        // These wait for the operator, whether the application runs or not.
        task("to-approve", "waiting", json!("approval")),
        task("to-decide", "waiting", json!("operator")),
        task("to-publish", "review", json!("publication")),
        halted,
        task("finished", "done", Value::Null),
        task("lost", "failed", Value::Null),
    ]});
    setup.fleet.answer("local", "task.list", tasks);
    let session = json!({"slug": "starting", "state": "none"});
    setup.fleet.answer("local", "agent.show", session);

    // Without an orchestrator, none of them moves.
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    assert!(setup.app.left_alone().is_empty());

    setup.fleet.world().orchestrator = Some("cat");
    let fleet = setup.fleet.clone();
    let later = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        fleet.answer("local", "status", status_of(&[]));
    });
    setup.run("orchestrator_start", json!({}));
    later.join().unwrap();
    started(&setup);
    let expected = ["queued", "limited", "starting", "elsewhere", "in-review"];
    assert_eq!(
        setup.app.left_alone(),
        expected.map(|name| format!("Title of {name}"))
    );

    // The session that was starting is stopped too.
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    setup.fleet.answer("local", "agent.stop", json!({}));
    setup.app.stop_agents().unwrap();
    let stopped = [("local".to_string(), json!({"slug": "starting"}))];
    assert_eq!(setup.fleet.sent("agent.stop"), stopped);
}

#[test]
fn what_cannot_be_read_holds_the_stop_of_the_agents_but_not_quitting() {
    let setup = setup();
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    setup.fleet.world().no_orchestrator.insert("local".into());
    assert!(setup.app.left_alone().is_empty());
    assert!(setup.app.stop_agents().is_err());
}

/// The command line has it so too: the operator who starts it in a terminal sees it here.
#[test]
fn the_orchestrator_of_the_workstation_needs_no_role() {
    let setup = setup();
    workstation(&setup, "running", json!(["sensei", "dev"]));
    let listed = |setup: &Setup| {
        let all = setup.app.dispatch("orchestrators", json!({})).unwrap();
        let all = all.as_array().unwrap().iter();
        let local = all.filter(|o| o["environment"] == "local");
        local.map(|o| o["state"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(listed(&setup), ["running"]);
    // Started elsewhere: it is left as it is, and not stopped from here.
    setup.run("orchestrator_start", json!({}));
    assert!(setup.fleet.sent("environment.request-roles").is_empty());
    assert_eq!(
        setup.code("orchestrator_stop", json!({})),
        "orchestrator_not_ours"
    );

    // Without its program, the workstation has none.
    setup.fleet.world().no_orchestrator.insert("local".into());
    assert!(listed(&setup).is_empty());
}

#[test]
fn starting_without_its_program_asks_for_the_role_that_brings_it() {
    let setup = setup();
    workstation(&setup, "stopped", json!(["sensei", "dev"]));
    setup.fleet.world().no_orchestrator.insert("local".into());
    let request = json!({"request": {"state": "applied"}});
    setup
        .fleet
        .answer("local", "environment.request-roles", request);
    // The made-up workstation never gets it.
    setup.code("orchestrator_start", json!({}));
    let asked = json!({"roles": ["dev", "orchestrator"]});
    assert_eq!(
        setup.fleet.sent("environment.request-roles"),
        [("local".to_string(), asked)]
    );
}

#[cfg(unix)]
#[test]
fn an_orchestrator_that_cannot_start_says_why() {
    let setup = setup();
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    setup.fleet.world().orchestrator = Some("echo first >&2; echo 'no matrix' >&2; exit 1");
    let refused = setup.app.dispatch("orchestrator_start", json!({}));
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, "orchestrator_failed");
    assert_eq!(refused.message, "no matrix");
    assert_eq!(own(&setup), false);
}

#[test]
fn a_project_is_not_given_to_an_orchestrator_that_does_not_run() {
    let setup = deployed("local");
    workstation(&setup, "stopped", json!(["sensei", "dev", "orchestrator"]));
    let args = json!({"environment": "local", "repository": "acme/demo"});
    assert_eq!(setup.code("project_assign", args), "orchestrator_stopped");
    assert!(setup.fleet.sent("project.assign").is_empty());
}

#[test]
fn the_workstation_alone_is_read_between_two_collections() {
    let setup = setup();
    // Nothing was collected: the first collection says what is wrong, if anything.
    assert_eq!(setup.run("local_now", json!({})), Value::Null);
    assert!(setup.fleet.sent("workspace.list").is_empty());

    setup.fleet.answer("local", "status", status_of(&["demo"]));
    let waiting = json!({"tasks": [a_task("waiting", Value::Null)]});
    setup.fleet.answer("local", "task.list", waiting.clone());
    setup.run("tasks", json!({}));
    setup.fleet.world().sent.clear();

    let now = setup.run("local_now", json!({}));
    assert_eq!(now["tasks"][0]["orchestrator"], "local");
    assert_eq!(now["tasks"][0]["task"]["state"], "waiting");
    assert_eq!(now["orchestrator"]["projects"], json!(["demo"]));
    assert!(now["workspaces"][0].is_object());
    let asked_elsewhere = || {
        setup
            .fleet
            .world()
            .sent
            .iter()
            .any(|(e, _, _)| e != "local")
    };
    assert!(!asked_elsewhere());
    // Nothing moved: what was collected still holds.
    setup.run("tasks", json!({}));
    assert!(!asked_elsewhere());

    let running = json!({"tasks": [a_task("running", Value::Null)]});
    setup.fleet.answer("local", "task.list", running);
    let now = setup.run("local_now", json!({}));
    assert_eq!(now["tasks"][0]["task"]["state"], "running");
    // The next reading never gives the state before.
    let tasks = setup.run("tasks", json!({}));
    assert_eq!(tasks["items"][0]["task"]["state"], "running");
    assert!(asked_elsewhere());
}

#[test]
fn a_workstation_that_did_not_answer_says_nothing_of_now() {
    let setup = setup();
    setup.fleet.silence("local");
    setup.run("list_environments", json!({}));
    assert_eq!(setup.run("local_now", json!({})), Value::Null);
}

#[test]
fn a_workstation_without_an_orchestrator_is_not_asked_for_tasks() {
    let setup = setup();
    let mut info = sample()["info"].clone();
    info["roles"] = json!(["dev"]);
    setup.fleet.answer("local", "environment.info", info);
    setup.fleet.answer("local", "status", status_of(&["demo"]));
    setup.run("list_environments", json!({}));
    // Its program is there without the role: it is followed too.
    let now = setup.run("local_now", json!({}));
    assert_eq!(now["orchestrator"]["state"], "running");
    assert_eq!(now["orchestrator"]["own"], false);
    setup.fleet.world().no_orchestrator.insert("local".into());
    setup.fleet.world().sent.clear();
    let now = setup.run("local_now", json!({}));
    assert_eq!(now["tasks"], Value::Null);
    assert_eq!(now["orchestrator"], Value::Null);
    assert!(setup.fleet.sent("task.list").is_empty());
}

#[test]
fn a_task_that_waits_for_something_else_is_read_again() {
    let setup = setup();
    let review = |reason: &str| json!({"tasks": [a_task("review", json!(reason))]});
    setup.fleet.answer("local", "task.list", review("reviewer"));
    setup.run("tasks", json!({}));
    // The same state: only what it waits for differs.
    setup
        .fleet
        .answer("local", "task.list", review("publication"));
    setup.run("local_now", json!({}));
    let tasks = setup.run("tasks", json!({}));
    assert_eq!(tasks["items"][0]["task"]["waiting_reason"], "publication");
}
