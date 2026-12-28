//! The scheduler with a fake clock and fake environments: nothing is called for real.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use spillway_common::envelope::ContractError;
use spillway_common::request::ORCHESTRATOR_COMMANDS;
use spillway_log::event::{Event, Tokens};

use super::*;
use crate::api;
use crate::task::sample;

mod again;
#[cfg(unix)]
mod approving;
mod relaunch;
mod rules;
mod stopping;

const MATRIX: &str = r#"
format = 1
[[levels]]
number = 1
meaning = "low"
[[levels]]
number = 2
meaning = "high"
[[models]]
id = "acme/one@1"
provider = "acme"
access = "free"
level = 1
private_code = true
[[models]]
id = "other/two@1"
provider = "other"
access = "free"
level = 1
private_code = true
[[models]]
id = "acme/top@1"
provider = "acme"
access = "subscription"
level = 2
validation = true
private_code = true
"#;

#[derive(Default)]
struct Machine {
    down: bool,
    roles: Vec<&'static str>,
    max: u32,
    providers: Vec<&'static str>,
    /// Slug to the session `agent.show` answers.
    workspaces: BTreeMap<String, Value>,
    /// The outcome of the next test run, and the definition file.
    tests: Option<&'static str>,
    definition: Option<String>,
    /// The lock `project.definition` answers; `None`: the answer says nothing of it.
    lock: Option<Value>,
    /// What the last session printed.
    log: Vec<String>,
    commit: String,
    /// Commands that answer this refusal.
    refuse: BTreeMap<&'static str, ErrorCode>,
    /// Slug to the branch of the workspace.
    branches: BTreeMap<String, String>,
    /// `workspace.up` keeps the workspace it could not bring up, as `spillway-env` does.
    up_fails: bool,
    /// The clone is in no group.
    ungrouped: bool,
    /// Another repository is cloned under the same name, in a group that comes first.
    namesake: bool,
    /// The runner it uses, the rules file, and what the forge has.
    runner: Option<&'static str>,
    rules: Option<String>,
    branches_there: BTreeMap<&'static str, &'static str>,
    pull_requests: BTreeMap<u64, &'static str>,
    /// Which agents must be isolated there; `None`: an environment that does not tell.
    isolation: Option<&'static str>,
    /// What `rule.show` answers.
    run: Option<&'static str>,
}

#[derive(Default)]
struct Fake {
    machines: Mutex<BTreeMap<String, Machine>>,
    calls: Mutex<Vec<(String, String, Value)>>,
    /// Stops the project `demo` of this store during the next call of this command.
    stop_during: Mutex<Option<(PathBuf, &'static str)>>,
}

impl Fake {
    fn change(&self, name: &str, change: impl FnOnce(&mut Machine)) {
        change(self.machines.lock().unwrap().get_mut(name).unwrap());
    }

    fn called(&self, command: &str) -> Vec<(String, Value)> {
        let calls = self.calls.lock().unwrap();
        calls
            .iter()
            .filter(|(_, c, _)| c == command)
            .map(|(e, _, a)| (e.clone(), a.clone()))
            .collect()
    }

    /// End the session of a workspace.
    fn end(&self, name: &str, slug: &str, outcome: &str, exit: Option<i32>) {
        self.change(name, |m| {
            let session = m.workspaces.get_mut(slug).unwrap();
            session["state"] = json!("exited");
            session["outcome"] = json!(outcome);
            session["exit_code"] = json!(exit);
            session["tokens_in"] = json!(10);
        });
    }
}

impl Environments for Fake {
    fn call(&self, environment: &str, command: &str, args: Value) -> Result<Value, CallError> {
        // The key of a remote orchestrator runs nothing else.
        assert!(ORCHESTRATOR_COMMANDS.contains(&command), "{command}");
        self.calls
            .lock()
            .unwrap()
            .push((environment.into(), command.into(), args.clone()));
        let mut stop = self.stop_during.lock().unwrap();
        if let Some((root, _)) = stop.take_if(|(_, during)| *during == command) {
            let store = Store {
                root,
                switches: crate::activation::Switches::Declared,
            };
            let mut projects = store.projects().unwrap();
            projects.get_mut("demo").unwrap().stopped_at = Some("2026-12-23T10:00:00Z".into());
            store.save_projects(&projects).unwrap();
        }
        let mut machines = self.machines.lock().unwrap();
        let machine = machines
            .get_mut(environment)
            .filter(|m| !m.down)
            .ok_or_else(|| CallError::Unreachable("down".into()))?;
        if let Some(code) = machine.refuse.get(command) {
            return Err(CallError::Refused(ContractError::new(*code, "refused")));
        }
        let slug = args["slug"].as_str().unwrap_or_default().to_string();
        Ok(match command {
            "environment.info" => json!({
                "name": environment, "kind": "remote", "roles": machine.roles, "runner": machine.runner,
                "os": null, "engine": "podman", "version": "0.1.0", "domain": "example.com",
                "url_scheme": "https",
                "limits": {"max_workspaces": machine.max, "ceiling": 8, "max_runs": null,
                           "runs_ceiling": null, "editable": false},
                "usage": {"workspaces": machine.workspaces.len()},
                "auto_update": "off", "update": null, "operator_set": true, "warnings": []
            }),
            "repo.list" => {
                let clone = |project: &str, remote: &str| {
                    json!({
                        "project": project, "forge": "github.com", "dir": "/r",
                        "remote": remote, "default_branch": "main",
                        "key": {"fingerprint": "SHA256:x"}, "has_up_command": false,
                        "min_version": null, "last_fetch": null,
                        "isolation_required": machine.isolation})
                };
                let project = if machine.ungrouped {
                    "demo"
                } else {
                    "group/demo"
                };
                let mut all = vec![clone(project, "github/acme/demo-site")];
                if machine.namesake {
                    all.insert(0, clone("a-group/demo", "github/other/demo"));
                }
                json!({ "repositories": all })
            }
            "provider.check" => {
                let providers: Vec<_> = machine
                    .providers
                    .iter()
                    .map(|p| json!({"provider": p, "configured": true, "responds": null}))
                    .collect();
                json!({ "providers": providers })
            }
            "workspace.up" => {
                let branch = args["branch"].as_str().unwrap();
                let slug = format!("demo-{}", branch.replace('/', "-"));
                machine
                    .workspaces
                    .entry(slug.clone())
                    .or_insert_with(|| json!({"state": "exited", "attempt": null}));
                machine.branches.insert(slug.clone(), branch.into());
                if machine.up_fails {
                    let refused = ContractError::new(ErrorCode::RuntimeError, "refused");
                    return Err(CallError::Refused(refused));
                }
                json!({ "slug": slug })
            }
            "workspace.list" => {
                let workspaces: Vec<_> = machine
                    .branches
                    .iter()
                    .map(|(slug, branch)| {
                        json!({"slug": slug, "project": "group/demo", "branch": branch,
                               "worktree": "/w", "url": null, "state": "failed", "error": null,
                               "containers": {"running": 0, "total": 0}, "warnings": [],
                               "created_at": "2026-12-23T10:00:00Z",
                               "created_by": "orchestrator"})
                    })
                    .collect();
                json!({ "workspaces": workspaces })
            }
            "agent.start" => {
                let session = json!({"state": "running", "attempt": args["attempt"],
                                     "role": args["role"],
                                     "exit_code": null, "outcome": null});
                machine.workspaces.insert(slug, session.clone());
                session
            }
            "agent.show" => machine.workspaces.get(&slug).cloned().ok_or_else(|| {
                CallError::Refused(ContractError::new(ErrorCode::UnknownWorkspace, "none"))
            })?,
            "agent.stop" => json!({}),
            "project.definition" => {
                let mut answer = json!({"definition": machine.definition,
                                        "rules": machine.rules, "omitted": [],
                                        "commit": machine.commit});
                if let Some(lock) = &machine.lock {
                    answer["lock"] = lock.clone();
                }
                answer
            }
            "workspace.tests-start" | "workspace.tests-show" => json!({
                "state": "exited", "outcome": machine.tests.unwrap_or("none"),
                "commit": machine.commit, "lines": ["assertion failed"]}),
            "project.refs" => {
                let branches: Vec<_> = machine
                    .branches_there
                    .iter()
                    .map(|(name, commit)| json!({"name": name, "commit": commit}))
                    .collect();
                let requests: Vec<_> = machine
                    .pull_requests
                    .iter()
                    .map(|(number, commit)| json!({"number": number, "commit": commit}))
                    .collect();
                json!({"project": "group/demo", "truncated": false,
                       "branches": branches, "pull_requests": requests})
            }
            "rule.start" => json!({"id": args["id"], "state": "running"}),
            "rule.show" => match machine.run {
                None => json!({"state": "running"}),
                Some(outcome) => json!({"state": "exited", "outcome": outcome, "exit_code": 3}),
            },
            "workspace.down" => json!({"slug": args["slug"]}),
            "agent.logs" => json!({"lines": machine.log}),
            "workspace.changes" => json!({"commit": machine.commit, "clean": true,
                "files": [{"path": "a\u{1b}b", "added": 3, "removed": null}]}),
            other => panic!("unexpected {other}"),
        })
    }
}

struct World {
    dir: tempfile::TempDir,
    store: Store,
    writer: Mutex<()>,
    fake: Fake,
    clock: Cell<Timestamp>,
    /// After [`MATRIX`].
    more_models: &'static str,
}

impl World {
    /// Project `demo` on `one` then `two`, both dev environments with room.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            root: dir.path().join("state"),
            switches: crate::activation::Switches::Declared,
        };
        store.prepare().unwrap();
        let fake = Fake::default();
        for name in ["one", "two"] {
            let machine = Machine {
                roles: vec!["dev"],
                max: 4,
                providers: vec!["acme", "other"],
                lock: Some(Value::Null),
                isolation: Some("never"),
                ..Machine::default()
            };
            fake.machines.lock().unwrap().insert(name.into(), machine);
        }
        let world = Self {
            dir,
            store,
            writer: Mutex::new(()),
            fake,
            clock: Cell::new("2026-12-23T10:00:00Z".parse().unwrap()),
            more_models: "",
        };
        world.project(None, None);
        world
    }

    fn project(&self, max_attempts: Option<u32>, timeout: Option<u64>) {
        let project = Project {
            environments: vec!["one".into(), "two".into()],
            assigned_at: "2026-12-23T00:00:00Z".into(),
            max_attempts,
            session_timeout_seconds: timeout,
            exported: false,
            stopped_at: None,
        };
        self.store
            .save_projects(&[("demo".to_string(), project)].into())
            .unwrap();
    }

    fn journal(&self) -> PathBuf {
        self.dir.path().join("attempts.jsonl")
    }

    fn add(&self, number: u32, level: u32) -> String {
        let mut task = sample();
        task.id = format!("20261223T00000000{number}Z-abc12{number}");
        task.level = level;
        self.store.save_task(&task).unwrap();
        task.id
    }

    fn task(&self, id: &str) -> Task {
        self.store.task(id).unwrap()
    }

    fn later(&self, seconds: i64) {
        self.clock
            .set(self.clock.get() + SignedDuration::from_secs(seconds));
    }

    fn tick(&self) {
        let now = || self.clock.get();
        let text = format!("{MATRIX}{}", self.more_models);
        let matrix = || Matrix::parse(&text).map_err(|_| Failure::runtime("matrix"));
        Scheduler {
            store: &self.store,
            writer: &self.writer,
            environments: &self.fake,
            matrix: &matrix,
            journal: &self.journal(),
            now: &now,
        }
        .tick()
        .unwrap();
    }

    fn request(&self, command: &str, args: Value) -> Result<Value, Failure> {
        let request = spillway_common::request::Request {
            command: command.into(),
            actor: spillway_common::request::Actor::Operator,
            args: args.as_object().unwrap().clone(),
        };
        let now = self.clock.get();
        let cx = api::Context {
            now: &now.to_string(),
            time: now,
            new_id: &|| Err("unused".into()),
            matrix: &|| Matrix::parse(MATRIX).map_err(|_| Failure::runtime("matrix")),
            environments: &self.fake,
            journal: &self.journal(),
        };
        api::mutate(&self.store, &cx, &request)
    }

    fn events(&self) -> Vec<Event> {
        let content = spillway_log::journal::read(&self.journal()).unwrap();
        assert!(content.skipped.is_empty(), "{:?}", content.skipped);
        content.events.into_iter().map(|(_, e)| e).collect()
    }
}

fn state(task: &Task) -> (State, Option<WaitingReason>) {
    (task.state, task.waiting_reason)
}

#[test]
fn one_attempt_goes_from_waiting_to_review_and_is_journalled() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Running, None), "{:?}", task.log);
    assert_eq!(task.environment, "one");
    assert_eq!(task.branch.as_deref(), Some("task/20261223-abc121"));
    assert_eq!(task.workspace.as_deref(), Some("demo-task-20261223-abc121"));
    assert_eq!(task.model.as_deref(), Some("acme/one@1"));
    assert_eq!(task.progress.percent, 20);
    let up = w.fake.called("workspace.up");
    assert_eq!(up[0].1["repo"], "group/demo");
    let start = &w.fake.called("agent.start")[0].1;
    assert_eq!(
        (&start["role"], &start["provider"], &start["model"]),
        (&json!("dev-back"), &json!("acme"), &json!("acme/one@1"))
    );
    assert_eq!(
        (&start["attempt"], &start["timeout_seconds"]),
        (&json!(1), &json!(7200))
    );
    assert!(start["brief"].as_str().unwrap().contains("do not push"));

    // Nothing changes while it runs.
    let revision = task.revision;
    w.tick();
    assert_eq!(w.task(&id).revision, revision);

    w.fake
        .end("one", task.workspace.as_deref().unwrap(), "done", Some(0));
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Review, Some(WaitingReason::Reviewer)));
    assert_eq!(task.attempts[0].outcome.as_deref(), Some("done"));
    let file = &task.result.as_ref().unwrap().files[0];
    assert_eq!((file.path.as_str(), file.added, file.removed), ("ab", 3, 0));
    assert_eq!(w.fake.called("workspace.changes")[0].1["base"], "main");

    let events = w.events();
    let [Event::Start(s), Event::Finish(f)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(
        (s.task.as_str(), s.repo.as_str(), s.project.as_deref()),
        (id.as_str(), "acme/demo-site", Some("demo"))
    );
    assert_eq!(
        (s.model.as_str(), s.language.as_str(), s.picked_by.as_str()),
        ("acme/one@1", "none", "matrix")
    );
    assert_eq!(
        (f.id.as_str(), f.outcome.as_str(), f.attempts, f.escalated),
        (s.id.as_str(), "done", 1, false)
    );
    assert_eq!(f.tokens_in, Tokens::Count(10));
    assert!(matches!(f.tokens_out, Tokens::Unknown(_)));
}

#[test]
fn tasks_are_served_in_order_within_the_limit_of_each_environment() {
    let w = World::new();
    w.fake.change("one", |m| m.max = 1);
    w.fake.change("two", |m| m.max = 1);
    let ids = [w.add(1, 1), w.add(2, 1), w.add(3, 1)];
    w.tick();
    assert_eq!(w.task(&ids[0]).environment, "one");
    assert_eq!(w.task(&ids[1]).environment, "two");
    assert_eq!(
        state(&w.task(&ids[2])),
        (State::Waiting, Some(WaitingReason::Limit))
    );
    // Not asked again at once.
    let calls = w.fake.called("environment.info").len();
    w.tick();
    assert_eq!(w.fake.called("environment.info").len(), calls);
}

#[test]
fn an_unreachable_or_unfit_environment_is_passed_over() {
    let w = World::new();
    w.fake.change("one", |m| m.down = true);
    w.fake.change("two", |m| m.roles = vec!["runner"]);
    let id = w.add(1, 1);
    w.tick();
    assert_eq!(
        state(&w.task(&id)),
        (State::Waiting, Some(WaitingReason::NoEnvironment))
    );
    w.fake.change("two", |m| {
        m.roles = vec!["dev"];
        m.providers = vec!["other"];
    });
    w.later(31);
    w.tick();
    let task = w.task(&id);
    // The model of a provider this environment has.
    assert_eq!(
        (task.environment.as_str(), task.model.as_deref()),
        ("two", Some("other/two@1"))
    );
}

#[test]
fn a_running_task_waits_for_its_environment_and_never_moves() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    w.fake.change("one", |m| m.down = true);
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Running, Some(WaitingReason::EnvironmentUnreachable))
    );
    assert_eq!(w.fake.called("agent.start").len(), 1);
    w.fake.change("one", |m| m.down = false);
    w.tick();
    assert_eq!(state(&w.task(&id)), (State::Running, None));
}

#[test]
fn a_quota_leaves_the_model_aside_and_the_next_one_is_tried() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "quota", Some(4));
    w.tick();
    assert_eq!(state(&w.task(&id)), (State::Waiting, None));
    assert_eq!(w.store.cooldowns().unwrap().len(), 1);
    w.tick();
    let task = w.task(&id);
    assert_eq!(task.model.as_deref(), Some("other/two@1"));
    // The same environment and workspace: the work is there.
    assert_eq!(w.fake.called("workspace.up")[1].0, "one");

    // Both in trouble: the task waits for one.
    w.fake.end("one", &slug, "error", Some(1));
    w.tick();
    w.tick();
    assert_eq!(
        state(&w.task(&id)),
        (State::Waiting, Some(WaitingReason::NoModel))
    );
    // A cool-down ends; a model that hit its quota on this task stays out.
    w.later(3601);
    w.tick();
    assert_eq!(w.task(&id).model.as_deref(), Some("other/two@1"));
}

#[test]
fn a_session_that_is_gone_is_an_interrupted_attempt_and_the_cap_ends_the_task() {
    let w = World::new();
    w.project(Some(2), None);
    let id = w.add(1, 1);
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    // The environment restarted: no session of this attempt.
    w.fake.change("one", |m| {
        m.workspaces
            .insert(slug.clone(), json!({"state": "exited", "attempt": null}));
    });
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Waiting, None));
    assert_eq!(task.attempts[0].outcome.as_deref(), Some("error"));
    assert!(task.log.iter().any(|e| e.message.contains("interrupted")));
    // Not the provider's fault.
    assert!(w.store.cooldowns().unwrap().is_empty());

    w.tick();
    w.fake.end("one", &slug, "gave-up", Some(3));
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        (task.state, task.error.as_deref()),
        (State::Failed, Some("too_many_attempts"))
    );
    // `task.retry` gives new attempts and keeps the old ones.
    w.request("task.retry", json!({ "task": id })).unwrap();
    w.tick();
    let task = w.task(&id);
    assert_eq!((task.state, task.attempts.len()), (State::Running, 3));
}

#[test]
fn the_top_level_waits_for_the_approval_and_keeps_it() {
    let w = World::new();
    let id = w.add(1, 2);
    w.tick();
    assert_eq!(
        state(&w.task(&id)),
        (State::Waiting, Some(WaitingReason::Approval))
    );
    assert!(w.fake.called("workspace.up").is_empty());
    let approve = json!({"task": id, "level": 2, "by": "Jane Doe"});
    w.request("task.approve", approve).unwrap();
    w.tick();
    let task = w.task(&id);
    assert_eq!(task.model.as_deref(), Some("acme/top@1"));
    let events = w.events();
    let [Event::Approve(a), Event::Start(s)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(s.approval.as_deref(), Some(a.id.as_str()));
}

const SANDBOXED: &str = "languages = [\"rust\"]\n[agents]\nisolation = \"sandbox\"\n";

#[test]
fn an_untrusted_project_gets_agents_only_in_a_sandbox_or_a_container() {
    let w = World::new();
    for name in ["one", "two"] {
        w.fake.change(name, |m| m.isolation = Some("always"));
    }
    let id = w.add(1, 1);
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Waiting, Some(WaitingReason::Operator))
    );
    let said = &task.log.last().unwrap().message;
    // The application finds the environment there.
    assert!(said.starts_with("one: ") || said.starts_with("two: "));
    assert!(said.contains("not trusted") && said.contains("agents.isolation"));
    // Nothing was made there, and no attempt is lost.
    assert!(task.attempts.is_empty() && w.events().is_empty());
    assert!(w.fake.called("workspace.up").is_empty());
    // The project moved to a sandbox.
    for name in ["one", "two"] {
        w.fake
            .change(name, |m| m.definition = Some(SANDBOXED.into()));
    }
    w.later(OPERATOR_SECONDS + 1);
    w.tick();
    assert_eq!(w.task(&id).state, State::Running);
    assert_eq!(
        w.fake.called("agent.start")[0].1.get("top_level"),
        None,
        "only said of a task at that level"
    );
}

#[test]
fn a_top_level_task_goes_where_it_shares_nothing_or_is_isolated() {
    // `None`: an environment that does not tell trusts nothing.
    for (first, takes) in [(Some("top_level"), "one"), (None, "two")] {
        let w = World::new();
        w.fake.change("one", |m| m.isolation = first);
        let (low, high) = (w.add(1, 1), w.add(2, 2));
        let approve = json!({"task": high, "level": 2, "by": "Jane Doe"});
        w.request("task.approve", approve).unwrap();
        w.tick();
        w.tick();
        assert_eq!(w.task(&low).environment, takes);
        assert_eq!(w.task(&high).environment, "two");
        let starts = w.fake.called("agent.start");
        assert!(starts
            .iter()
            .any(|(on, args)| on == "two" && args["top_level"] == true));
    }
}

#[test]
fn a_top_level_task_without_a_place_says_where_and_what_to_set() {
    let w = World::new();
    for name in ["one", "two"] {
        w.fake.change(name, |m| m.isolation = Some("top_level"));
    }
    let id = w.add(1, 2);
    let approve = json!({"task": id, "level": 2, "by": "Jane Doe"});
    w.request("task.approve", approve).unwrap();
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Waiting, Some(WaitingReason::Operator))
    );
    // The application recognizes this wait there.
    let said = &task.log.last().unwrap().message;
    assert!(said.starts_with("one: ") || said.starts_with("two: "));
    assert!(said.contains("agents.isolation"), "{said}");
    assert!(task.attempts.is_empty());
}

/// `spillway-env` refuses an argument it does not know.
#[test]
fn the_top_level_is_told_only_to_an_environment_that_knows_the_rule() {
    for (isolation, told) in [(Some("top_level"), json!(true)), (None, Value::Null)] {
        let world = || {
            let w = World::new();
            w.fake.change("one", |m| {
                m.isolation = isolation;
                m.definition = Some(SANDBOXED.into());
            });
            w
        };
        // The author.
        let w = world();
        let id = w.add(1, 2);
        let approve = json!({"task": id, "level": 2, "by": "Jane Doe"});
        w.request("task.approve", approve).unwrap();
        w.tick();
        let starts = w.fake.called("agent.start");
        assert_eq!((starts.len(), starts[0].0.as_str()), (1, "one"));
        assert_eq!(starts[0].1["top_level"], told, "{isolation:?}");
        // The reviewer of an attempt made at the top level.
        let w = world();
        let id = w.add(1, 1);
        w.tick();
        let mut task = w.task(&id);
        task.attempts[0].level = 2;
        w.store.save_task(&task).unwrap();
        let slug = task.workspace.unwrap();
        w.fake.end("one", &slug, "done", Some(0));
        w.tick();
        w.tick();
        let starts = w.fake.called("agent.start");
        assert_eq!(starts[1].1["role"], "review-code");
        assert_eq!(starts[1].1["top_level"], told, "{isolation:?}");
    }
}

#[test]
fn a_review_waits_too_when_the_project_becomes_untrusted() {
    let w = World::new();
    let id = w.reviewed();
    w.review(&id, "accepted");
    let starts = w.fake.called("agent.start").len();
    for name in ["one", "two"] {
        w.fake.change(name, |m| m.isolation = Some("always"));
    }
    w.tick();
    assert_eq!(w.fake.called("agent.start").len(), starts);
    let task = w.task(&id);
    assert_eq!(task.state, State::Review);
    assert!(task.log.last().unwrap().message.contains("not trusted"));
}

#[test]
fn a_top_level_by_default_does_not_run_unattended_beside_the_orchestrator() {
    let dev = || vec!["dev"];
    let both = || vec!["dev", "orchestrator"];
    let waits = (State::Waiting, Some(WaitingReason::Approval));
    assert_eq!(top_level_by_default("one", both()), waits);
    // The orchestrator is on the workstation whatever its roles say, on a server only by its role.
    assert_eq!(top_level_by_default("local", dev()), waits);
    assert_eq!(top_level_by_default("one", dev()).0, State::Running);
}

/// A task of a project whose tasks are all of the top level, on this only environment.
fn top_level_by_default(name: &str, roles: Vec<&'static str>) -> (State, Option<WaitingReason>) {
    let w = World::new();
    let mut machine = w.fake.machines.lock().unwrap().remove("one").unwrap();
    machine.roles = roles;
    w.fake.machines.lock().unwrap().clear();
    w.fake.machines.lock().unwrap().insert(name.into(), machine);
    let mut projects = w.store.projects().unwrap();
    projects.get_mut("demo").unwrap().environments = vec![name.into()];
    w.store.save_projects(&projects).unwrap();
    let id = w.add(1, 1);
    let matrix = format!("{MATRIX}\n[projects.demo]\ndefault_level_5 = true\n");
    let now = || w.clock.get();
    let load = || Matrix::parse(&matrix).map_err(|_| Failure::runtime("matrix"));
    Scheduler {
        store: &w.store,
        writer: &w.writer,
        environments: &w.fake,
        matrix: &load,
        journal: &w.journal(),
        now: &now,
    }
    .tick()
    .unwrap();
    state(&w.task(&id))
}

#[test]
fn a_refused_command_leaves_the_task_for_the_operator_on_that_environment() {
    let w = World::new();
    w.fake.change("one", |m| {
        m.refuse
            .insert("workspace.up", ErrorCode::CommandNotApproved);
    });
    let id = w.add(1, 1);
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Waiting, Some(WaitingReason::Operator))
    );
    assert_eq!(task.environment, "one");
    assert!(task
        .log
        .iter()
        .any(|e| e.message.contains("command_not_approved")));
    assert!(w.events().is_empty());
}

#[test]
fn a_refused_session_is_an_attempt_that_does_not_repeat_at_once() {
    let w = World::new();
    w.fake.change("one", |m| {
        m.refuse.insert("agent.start", ErrorCode::NotConfigured);
    });
    let id = w.add(1, 1);
    w.tick();
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Waiting, Some(WaitingReason::Operator))
    );
    assert_eq!((task.attempts.len(), w.events().len()), (1, 2));
}

#[test]
fn a_session_past_its_limit_is_stopped() {
    let w = World::new();
    w.project(None, Some(600));
    let id = w.add(1, 1);
    w.tick();
    w.later(600);
    w.tick();
    assert!(w.fake.called("agent.stop").is_empty());
    w.later(61);
    w.tick();
    assert_eq!(w.fake.called("agent.stop").len(), 1);
    assert_eq!(w.task(&id).state, State::Running);
}

#[test]
fn a_journal_that_cannot_be_written_stops_the_task_before_any_session() {
    let w = World::new();
    std::fs::create_dir(w.journal()).unwrap();
    let id = w.add(1, 1);
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        (task.state, task.error.as_deref()),
        (State::Failed, Some("journal_unavailable"))
    );
    assert!(w.fake.called("agent.start").is_empty());
}

#[test]
fn stopping_a_task_stops_its_session_and_closes_the_attempt() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    w.fake.change("one", |m| m.down = true);
    let refused = w.request("task.stop", json!({ "task": id })).unwrap_err();
    assert_eq!(refused.code, "runtime_error");
    assert_eq!(w.task(&id).state, State::Running);
    w.fake.change("one", |m| m.down = false);
    w.request("task.stop", json!({ "task": id })).unwrap();
    let task = w.task(&id);
    assert_eq!(
        (task.state, task.error.as_deref()),
        (State::Failed, Some("stopped"))
    );
    assert_eq!(w.fake.called("agent.stop").len(), 2);
    assert_eq!(w.events().len(), 2);
    let again = w.request("task.stop", json!({ "task": id })).unwrap_err();
    assert_eq!(again.code, "invalid_state");
}

#[test]
fn a_change_made_meanwhile_is_not_overwritten() {
    let w = World::new();
    let id = w.add(1, 1);
    let seen = w.task(&id);
    w.request("task.stop", json!({ "task": id })).unwrap();
    let now = || w.clock.get();
    let matrix = || Matrix::parse(MATRIX).map_err(|_| Failure::runtime("matrix"));
    let scheduler = Scheduler {
        store: &w.store,
        writer: &w.writer,
        environments: &w.fake,
        matrix: &matrix,
        journal: &w.journal(),
        now: &now,
    };
    scheduler.start(seen).unwrap();
    assert_eq!(w.task(&id).state, State::Failed);
    // Its attempt is closed in the journal, and no session started.
    assert!(w.fake.called("agent.start").is_empty());
}

#[test]
fn a_task_whose_workspace_failed_to_start_is_tried_again_in_its_own_place() {
    let w = World::new();
    w.fake.change("one", |m| {
        m.max = 1;
        m.up_fails = true;
    });
    let id = w.add(1, 1);
    w.tick();
    assert_eq!(
        state(&w.task(&id)),
        (State::Waiting, Some(WaitingReason::Operator))
    );
    w.fake.change("one", |m| m.up_fails = false);
    w.later(OPERATOR_SECONDS + 1);
    w.tick();
    assert_eq!(w.task(&id).state, State::Running);
}

#[test]
fn an_approval_names_the_repository_the_attempt_names() {
    for ungrouped in [false, true] {
        let w = World::new();
        for name in ["one", "two"] {
            w.fake.change(name, |m| m.ungrouped = ungrouped);
        }
        let id = w.add(1, 2);
        let approve = json!({"task": id, "level": 2, "by": "Jane Doe"});
        w.request("task.approve", approve).unwrap();
        w.tick();
        let events = w.events();
        let [Event::Approve(a), Event::Start(s)] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(s.repo, "acme/demo-site");
        assert!(a.is_of(&s.task, &s.repo));
    }
}

#[test]
fn two_projects_of_the_same_name_are_never_guessed() {
    let w = World::new();
    w.fake.change("one", |m| m.namesake = true);
    w.fake.change("two", |m| m.down = true);
    let id = w.add(1, 1);
    w.tick();
    let task = w.task(&id);
    assert_eq!(
        (task.state, task.waiting_reason),
        (State::Waiting, Some(WaitingReason::Operator))
    );
    assert!(w.fake.called("workspace.up").is_empty());
    let said = &task.log.last().unwrap().message;
    assert!(said.contains("a-group/demo, group/demo"), "{said}");

    // Another environment that has only one of them takes it.
    w.fake.change("two", |m| m.down = false);
    w.later(OPERATOR_SECONDS + 1);
    w.tick();
    assert_eq!(w.task(&id).state, State::Running);
    assert_eq!(w.fake.called("workspace.up")[0].0, "two");
}

#[test]
fn a_task_file_that_cannot_be_read_does_not_stop_the_others() {
    let w = World::new();
    let id = w.add(2, 1);
    let damaged = w
        .dir
        .path()
        .join("state/tasks/20261223T000000001Z-abc121.json");
    std::fs::write(damaged, "{").unwrap();
    let now = || w.clock.get();
    let matrix = || Matrix::parse(MATRIX).map_err(|_| Failure::runtime("matrix"));
    let ticked = Scheduler {
        store: &w.store,
        writer: &w.writer,
        environments: &w.fake,
        matrix: &matrix,
        journal: &w.journal(),
        now: &now,
    }
    .tick();
    assert!(ticked.is_err(), "the damaged file is reported");
    assert_eq!(w.task(&id).state, State::Running);
}

impl World {
    /// The reviewer now at work ends with this verdict.
    fn review(&self, id: &str, verdict: &str) {
        let task = self.task(id);
        let code = task.reviewing.unwrap().code;
        self.fake.change("one", |m| {
            m.log = vec![
                "a remark\u{1b}[2J".into(),
                format!("VERDICT-{code}: {verdict}"),
            ];
        });
        self.fake
            .end("one", &task.workspace.unwrap(), "done", Some(0));
        self.tick();
        // The last one accepted: the next look starts the workspace again.
        if self.task(id).reviewing.is_some_and(|r| r.step == 2) {
            self.tick();
        }
    }

    /// A task whose first attempt is done and whose first reviewer is at work.
    fn reviewed(&self) -> String {
        let id = self.add(1, 1);
        self.tick();
        let slug = self.task(&id).workspace.unwrap();
        self.fake.end("one", &slug, "done", Some(0));
        self.tick();
        self.tick();
        id
    }
}

#[test]
fn a_task_waits_for_the_operator_while_the_pinned_version_is_not_its_own() {
    let own = spillway_common::version();
    for lock in [
        Some(json!({"version": "999.0.0"})),
        Some(json!({"version": "0.0.1"})),
        Some(json!({"version": null})),
        None,
    ] {
        let w = World::new();
        w.fake.change("one", |m| m.lock = lock.clone());
        // The look at the rules asks every environment: it is over before the task comes.
        w.tick();
        let asked = w.fake.called("environment.info").len();
        let id = w.add(1, 1);
        w.tick();
        let task = w.task(&id);
        assert_eq!(
            state(&task),
            (State::Waiting, Some(WaitingReason::Operator)),
            "{lock:?}"
        );
        assert!(w.fake.called("workspace.up").is_empty(), "{lock:?}");
        // The second environment would not change the answer: it is not asked.
        assert_eq!(
            w.fake.called("environment.info").len(),
            asked + 1,
            "{lock:?}"
        );
        let said = &task.log.last().unwrap().message;
        if let Some(pinned) = lock.as_ref().and_then(|l| l["version"].as_str()) {
            assert!(
                said.contains(&format!("install Spillway {pinned}")),
                "{said}"
            );
        }

        w.fake
            .change("one", |m| m.lock = Some(json!({ "version": own })));
        w.later(OPERATOR_SECONDS + 1);
        w.tick();
        assert_eq!(state(&w.task(&id)), (State::Running, None), "{lock:?}");
    }
}

#[test]
fn no_reviewer_starts_while_the_pinned_version_is_not_its_own() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake
        .change("one", |m| m.lock = Some(json!({"version": "999.0.0"})));
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    w.tick();
    assert_eq!(w.fake.called("agent.start").len(), 1);
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Review, Some(WaitingReason::Reviewer)));
    assert!(task.log.last().unwrap().message.contains("999.0.0"));
}

#[test]
fn an_accepted_work_is_read_by_each_reviewer_then_waits_for_publication() {
    let w = World::new();
    let id = w.reviewed();
    let starts = w.fake.called("agent.start");
    let review = &starts[1].1;
    assert_eq!(
        (&review["role"], &review["model"], &review["attempt"]),
        (&json!("review-code"), &json!("other/two@1"), &json!(1))
    );
    assert!(review["brief"].as_str().unwrap().contains("from main"));
    w.review(&id, "accepted");
    w.tick();
    assert_eq!(w.fake.called("agent.start")[2].1["role"], "review-security");
    w.review(&id, "accepted");
    let task = w.task(&id);
    assert_eq!(
        state(&task),
        (State::Review, Some(WaitingReason::Publication))
    );
    assert_eq!(task.review.unwrap().state, "accepted");
    let reviews = w
        .events()
        .into_iter()
        .filter(|e| matches!(e, Event::Review(r) if r.verdict == "accepted"))
        .count();
    assert_eq!(reviews, 2);
}

/// The environment calls the clone `group/demo`, the approval names `acme/demo-site`.
#[test]
fn the_approval_of_the_top_level_serves_its_reviews_too() {
    let mut w = World::new();
    w.more_models = "[[models]]\nid = \"other/top@1\"\nprovider = \"other\"\naccess = \"free\"\n\
                     level = 2\nvalidation = true\nprivate_code = true\n";
    let id = w.add(1, 2);
    let approve = json!({"task": id, "level": 2, "by": "Jane Doe"});
    w.request("task.approve", approve).unwrap();
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    w.tick();
    let log = w.task(&id).log;
    let starts = w.fake.called("agent.start");
    assert_eq!(starts.len(), 2, "{log:?}");
    assert_eq!(starts[1].1["role"], "review-code");
    w.review(&id, "accepted");
    w.tick();
    assert_eq!(w.fake.called("agent.start")[2].1["role"], "review-security");
}

#[test]
fn a_refused_review_gives_a_fixer_the_remarks_and_counts_as_a_failure() {
    let w = World::new();
    let id = w.reviewed();
    w.review(&id, "changes");
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Waiting, None));
    assert!(task.attempts[0].refused);
    w.tick();
    let start = &w.fake.called("agent.start")[2].1;
    assert_eq!(
        (&start["role"], &start["attempt"]),
        (&json!("fixer"), &json!(2))
    );
    let brief = start["brief"].as_str().unwrap();
    assert!(brief.contains("a remark[2J"), "{brief}");

    // Two failures: the matrix moves the task up, which needs the operator.
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    w.tick();
    w.review(&id, "rejected");
    w.tick();
    assert_eq!(
        state(&w.task(&id)),
        (State::Waiting, Some(WaitingReason::Approval))
    );
}

#[test]
fn a_review_without_verdict_or_of_a_changed_branch_is_done_again() {
    let w = World::new();
    let id = w.reviewed();
    let slug = w.task(&id).workspace.unwrap();
    // No verdict line.
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    assert_eq!(
        state(&w.task(&id)),
        (State::Review, Some(WaitingReason::Reviewer))
    );
    w.tick();
    w.fake.change("one", |m| m.commit = "moved".into());
    w.review(&id, "accepted");
    let task = w.task(&id);
    assert_eq!(task.reviewing.as_ref().unwrap().step, 0);
    assert_eq!(task.reviewing.as_ref().unwrap().silent, 2);
    w.tick();
    w.fake.end("one", &slug, "error", None);
    w.tick();
    // Three in a row: not at once again.
    let starts = w.fake.called("agent.start").len();
    w.tick();
    assert_eq!(w.fake.called("agent.start").len(), starts);
    assert!(w.events().iter().all(|e| !matches!(e, Event::Review(_))));
}

#[test]
fn what_is_accepted_is_one_commit_that_every_review_read() {
    // The second reviewer is at work, or the project turned it off.
    for security in [true, false] {
        let w = World::new();
        w.fake.change("one", |m| {
            m.commit = "first".into();
            m.definition = Some(format!(
                "languages = [\"rust\"]\n[agents]\nreview-security = {{ enabled = {security} }}\n"
            ));
        });
        let id = w.reviewed();
        w.review(&id, "accepted");
        w.fake.change("one", |m| m.commit = "second".into());
        w.tick();
        let task = w.task(&id);
        assert_eq!(state(&task), (State::Review, Some(WaitingReason::Reviewer)));
        assert_eq!((task.reviewing, task.accepted), (None, None));
        assert_eq!(w.fake.called("agent.start").len(), 2);

        // From the first reviewer again, on what is there now.
        w.later(OPERATOR_SECONDS + 1);
        w.tick();
        let again = w.task(&id).reviewing.unwrap();
        assert_eq!((again.step, again.commit.as_str()), (0, "second"));
        w.review(&id, "accepted");
        w.tick();
        w.tick();
        if security {
            w.review(&id, "accepted");
        }
        assert_eq!(w.task(&id).accepted.as_deref(), Some("second"));
    }
}

#[test]
fn no_review_by_the_author_model() {
    let w = World::new();
    w.fake.change("one", |m| m.providers = vec!["acme"]);
    let id = w.reviewed();
    assert_eq!(w.fake.called("agent.start").len(), 1);
    assert!(w
        .task(&id)
        .log
        .iter()
        .any(|e| e.message.contains("other than the author's")));
}

#[test]
fn declared_tests_must_pass_before_any_review() {
    let w = World::new();
    w.fake
        .change("one", |m| m.tests = Some("runner_unreachable"));
    let id = w.add(1, 1);
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Waiting, Some(WaitingReason::Runner)));
    assert!(task.active.unwrap().testing.is_some());
    assert_eq!(w.fake.called("agent.start").len(), 1);

    // Red: the attempt fails and the fixer reads the output.
    w.fake.change("one", |m| m.tests = Some("red"));
    w.later(60);
    w.tick();
    let task = w.task(&id);
    assert_eq!(task.attempts[0].tests.as_deref(), Some("red"));
    assert_eq!(w.fake.called("agent.start").len(), 1);
    w.tick();
    let start = &w.fake.called("agent.start")[1].1;
    assert_eq!(start["role"], "fixer");
    assert!(start["brief"]
        .as_str()
        .unwrap()
        .contains("assertion failed"));

    w.fake.change("one", |m| m.tests = Some("passed"));
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Review, Some(WaitingReason::Reviewer)));
    assert_eq!(task.result.unwrap().tests.as_deref(), Some("green"));
}

#[test]
fn giving_up_is_a_failure_that_the_fixer_takes_over() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "gave-up", Some(3));
    w.tick();
    w.tick();
    assert_eq!(w.fake.called("agent.start")[1].1["role"], "fixer");
}

#[test]
fn the_project_turns_agents_off() {
    let w = World::new();
    w.fake.change("one", |m| {
        m.definition =
            Some("languages = [\"rust\"]\n[agents]\ndev-back = { enabled = false }\n".into());
    });
    let id = w.add(1, 1);
    w.tick();
    assert_eq!(w.task(&id).error.as_deref(), Some("agent_inactive"));
}

#[test]
fn a_published_and_merged_task_is_done_and_its_workspace_removed() {
    let w = World::new();
    let id = w.reviewed();
    w.review(&id, "accepted");
    w.tick();
    w.review(&id, "accepted");
    assert_eq!(w.task(&id).accepted.as_deref(), Some(""));
    let early = json!({"task": id, "state": "merged"});
    assert_eq!(
        w.request("task.pull-request", early).unwrap_err().code,
        "invalid_state"
    );
    w.request(
        "task.publication",
        json!({"task": id, "number": 7, "title": "A search field"}),
    )
    .unwrap();
    assert_eq!(w.task(&id).pull_request.unwrap().state, "open");
    w.request("task.pull-request", json!({"task": id, "state": "merged"}))
        .unwrap();
    let task = w.task(&id);
    assert_eq!((task.state, task.progress.percent), (State::Done, 100));

    w.tick();
    w.tick();
    let downs = w.fake.called("workspace.down");
    assert_eq!(downs.len(), 1);
    assert!(downs[0].1.get("force").is_none(), "{downs:?}");
    assert_eq!(w.task(&id).removal.as_deref(), Some("removed"));
}

#[test]
fn a_worktree_with_changes_keeps_its_workspace() {
    let w = World::new();
    let id = w.reviewed();
    w.review(&id, "accepted");
    w.tick();
    w.review(&id, "accepted");
    let report = json!({"task": id, "number": 7, "title": "t"});
    w.request("task.publication", report).unwrap();
    w.request("task.pull-request", json!({"task": id, "state": "merged"}))
        .unwrap();
    w.fake.change("one", |m| {
        m.refuse.insert("workspace.down", ErrorCode::WorktreeDirty);
    });
    w.tick();
    w.later(600);
    w.tick();
    assert_eq!(w.fake.called("workspace.down").len(), 1);
    let task = w.task(&id);
    assert_eq!(task.removal.as_deref(), Some("kept"));
    assert!(task.log.last().unwrap().message.contains("has changes"));
}

#[test]
fn a_project_is_exported_imported_and_released_with_events() {
    let w = World::new();
    let id = w.add(1, 1);
    w.tick();
    assert_eq!(w.task(&id).state, State::Running);
    let release = json!({"project": "demo"});
    let early = w.request("project.release", release.clone()).unwrap_err();
    assert_eq!(early.code, "invalid_state");

    let exported = w.request("project.export", release.clone()).unwrap();
    assert_eq!(w.fake.called("agent.stop").len(), 1);
    assert_eq!(exported["tasks"][0]["state"], "waiting");
    assert_eq!(exported["tasks"][0]["attempts"][0]["outcome"], "error");
    // Left alone while it moves.
    w.later(600);
    w.tick();
    assert_eq!(w.fake.called("agent.start").len(), 1);

    let other = World::new();
    let mut projects = other.store.projects().unwrap();
    projects.clear();
    other.store.save_projects(&projects).unwrap();
    let import = json!({"project": "demo", "tasks": exported["tasks"]});
    other.request("project.import", import.clone()).unwrap();
    assert_eq!(other.task(&id).state, State::Waiting);
    other.tick();
    assert!(other.fake.called("agent.start").is_empty());
    let mut hostile = exported["tasks"].clone();
    hostile[0]["id"] = json!("../../escape");
    let refused = json!({"project": "demo", "tasks": hostile});
    assert!(other.request("project.import", refused).is_err());

    // Never assigned there: what was imported can be removed, once.
    other.request("project.release", release.clone()).unwrap();
    assert!(other.store.tasks().unwrap().is_empty());
    let again = other.request("project.release", release.clone());
    assert_eq!(again.unwrap_err().code, "project_not_assigned");
    other.request("project.import", import).unwrap();

    w.request("project.release", release).unwrap();
    assert!(w.store.tasks().unwrap().is_empty());

    // A transition worth telling is an event.
    other.request("task.stop", json!({ "task": id })).unwrap();
    let events = crate::events::list(&other.store.root, 0).unwrap();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!((events[0].kind.as_str(), events[0].seq), ("task.failed", 1));
    assert!(crate::events::list(&other.store.root, 1)
        .unwrap()
        .is_empty());
}

#[test]
fn an_event_written_after_a_cut_line_is_not_lost() {
    use std::io::Write;
    let w = World::new();
    let first = w.add(1, 1);
    let second = w.add(2, 1);
    w.request("task.stop", json!({ "task": first })).unwrap();
    // The orchestrator was killed in the middle of a write.
    std::fs::OpenOptions::new()
        .append(true)
        .open(w.store.root.join("events.jsonl"))
        .unwrap()
        .write_all(br#"{"seq":2,"at":"2026-"#)
        .unwrap();
    w.request("task.stop", json!({ "task": second })).unwrap();
    let events = crate::events::list(&w.store.root, 0).unwrap();
    let told: Vec<_> = events.iter().map(|e| (e.seq, e.task.as_str())).collect();
    assert_eq!(told, [(1, first.as_str()), (2, second.as_str())]);
}

/// The lines of `events.jsonl` with these numbers.
fn event_lines(numbers: std::ops::RangeInclusive<u64>) -> String {
    numbers
        .map(|seq| {
            json!({"seq": seq, "at": "2026-12-23T10:00:00Z", "type": "task.done", "task": "t",
                   "project": "demo", "environment": "one"})
            .to_string()
                + "\n"
        })
        .collect()
}

/// The numbers of the whole lines of a file.
fn numbers(file: &std::path::Path) -> Vec<u64> {
    let text = std::fs::read_to_string(file).unwrap();
    let whole = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    whole.map(|e| e["seq"].as_u64().unwrap()).collect()
}

#[test]
fn the_oldest_events_leave_room_for_the_new_ones() {
    let w = World::new();
    let id = w.add(1, 1);
    let file = w.store.root.join("events.jsonl");
    std::fs::write(&file, event_lines(1..=20_000)).unwrap();
    w.request("task.stop", json!({ "task": id })).unwrap();
    // What a client reads: page after page, twenty at most.
    let mut after = 0;
    let mut read = Vec::new();
    for _ in 0..20 {
        let page = crate::events::list(&w.store.root, after).unwrap();
        after = page.last().map_or(after, |e| e.seq);
        read.extend(page);
    }
    let last = read.last().unwrap();
    assert_eq!((last.seq, last.task.as_str()), (20_001, id.as_str()));
    assert_eq!(read[0].seq, 15_001);
    // The older ones are kept aside.
    let old = w.store.root.join("events.old.jsonl");
    assert!(numbers(&old).into_iter().eq(1..=15_000));

    // Once more, much later.
    std::fs::write(&file, event_lines(15_001..=30_000)).unwrap();
    let id = w.add(2, 1);
    w.request("task.stop", json!({ "task": id })).unwrap();
    assert!(numbers(&old).into_iter().eq(1..=25_000));
    assert!(numbers(&file).into_iter().eq(25_001..=30_001));

    // The numbers go on without the file.
    std::fs::remove_file(&file).unwrap();
    let id = w.add(3, 1);
    w.request("task.stop", json!({ "task": id })).unwrap();
    assert_eq!(numbers(&file), [25_001]);
}

#[test]
fn an_interrupted_archive_goes_on_without_losing_or_repeating_an_event() {
    let whole = event_lines(1..=15_000);
    let middle = event_lines(1..=7_000).len() + 20;
    // Stopped in the middle of a line, then between the copy and the replacement of the file.
    for copied in [&whole[..middle], &whole] {
        let w = World::new();
        let id = w.add(1, 1);
        let file = w.store.root.join("events.jsonl");
        let old = w.store.root.join("events.old.jsonl");
        std::fs::write(&file, event_lines(1..=20_000)).unwrap();
        std::fs::write(&old, copied).unwrap();
        w.request("task.stop", json!({ "task": id })).unwrap();
        assert!(numbers(&old).into_iter().eq(1..=15_000));
        assert!(numbers(&file).into_iter().eq(15_001..=20_001));
    }
}

#[test]
fn a_project_whose_export_fails_is_taken_back_with_its_limits() {
    let w = World::new();
    let mut projects = w.store.projects().unwrap();
    let before = projects.get_mut("demo").unwrap();
    before.max_attempts = Some(7);
    before.session_timeout_seconds = Some(600);
    let before = before.clone();
    w.store.save_projects(&projects).unwrap();
    w.add(1, 1);
    w.tick();
    // The session cannot be stopped.
    w.fake.change("one", |m| m.down = true);
    let export = w.request("project.export", json!({"project": "demo"}));
    assert_eq!(export.unwrap_err().code, "runtime_error");
    let back = json!({"project": "demo", "environments": before.environments});
    w.request("project.assign", back).unwrap();
    let after = &w.store.projects().unwrap()["demo"];
    assert_eq!(
        (after.max_attempts, after.session_timeout_seconds),
        (Some(7), Some(600))
    );
}

#[test]
fn without_a_pass_of_its_declared_tests_a_task_is_never_published() {
    let w = World::new();
    let id = w.add(1, 1);
    // e2e red, the runner unreachable, a run that could not be made, stopped or too long.
    w.fake
        .change("one", |m| m.tests = Some("runner_unreachable"));
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "done", Some(0));
    let publish = json!({"task": id, "number": 1, "title": "t"});
    let never = || {
        w.later(400);
        w.tick();
        let task = w.task(&id);
        assert_ne!(task.state, State::Review, "{task:?}");
        assert!(w.request("task.publication", publish.clone()).is_err());
    };
    for outcome in ["runner_unreachable", "error", "timeout", "cancelled"] {
        w.fake.change("one", |m| m.tests = Some(outcome));
        never();
        never();
    }
    for code in [
        ErrorCode::CommandNotApproved,
        ErrorCode::NotConfigured,
        ErrorCode::WorktreeDirty,
    ] {
        w.fake.change("one", |m| {
            m.refuse.insert("workspace.tests-start", code);
            m.refuse.insert("workspace.tests-show", code);
        });
        never();
        never();
    }
    w.fake.change("one", |m| {
        m.refuse.clear();
        m.tests = Some("red");
    });
    never();
    never();
    assert_eq!(w.task(&id).attempts[0].tests.as_deref(), Some("red"));
}

#[test]
fn finished_tasks_are_purged_after_90_days() {
    let w = World::new();
    w.project(None, None);
    let failed = w.add(1, 1);
    let kept = w.add(2, 1);
    let day = 24 * 3600;
    let logged = |id: &str, state: State| {
        let mut task = w.task(id);
        task.state = state;
        task.waiting_reason = None;
        note(&mut task, &w.clock.get().to_string(), "ended");
        w.store.save_task(&task).unwrap();
    };
    logged(&failed, State::Failed);
    // Done, but its workspace is still to be removed.
    let mut task = w.task(&kept);
    task.workspace = Some("demo-x".into());
    w.store.save_task(&task).unwrap();
    logged(&kept, State::Done);
    w.fake.change("one", |m| m.down = true);
    w.later(89 * day);
    w.tick();
    assert_eq!(w.store.tasks().unwrap().len(), 2);
    w.later(2 * day);
    w.tick();
    let left: Vec<_> = w.store.tasks().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, kept);
}

#[test]
fn the_operator_closes_a_task_as_done_and_links_its_card() {
    let w = World::new();
    w.project(None, None);
    let id = w.add(1, 1);
    let card = json!({"id": "c1", "title": "A card", "list": "Doing"});
    w.request("task.link", json!({"task": id, "card": card}))
        .unwrap();
    assert_eq!(w.task(&id).card.unwrap().title, "A card");
    assert!(w.request("task.link", json!({ "task": id })).is_err());

    let mut task = w.task(&id);
    task.state = State::Review;
    task.waiting_reason = Some(WaitingReason::Publication);
    w.store.save_task(&task).unwrap();
    w.request(
        "task.publication",
        json!({"task": id, "number": 3, "title": "t"}),
    )
    .unwrap();
    let report = |args: Value| w.request("task.pull-request", args);
    assert!(report(json!({"task": id, "state": "open", "done": true})).is_err());
    // Closed first, then closed as done.
    report(json!({"task": id, "state": "closed"})).unwrap();
    assert_eq!(w.task(&id).state, State::Review);
    report(json!({"task": id, "state": "closed", "done": true})).unwrap();
    assert_eq!(w.task(&id).state, State::Done);
}

#[test]
fn the_machine_with_both_roles_is_warned_about() {
    let w = World::new();
    w.fake.machines.lock().unwrap().insert(
        "local".into(),
        Machine {
            roles: vec!["dev"],
            ..Machine::default()
        },
    );
    assert_eq!(api::shared_environment(&w.fake), None);
    w.fake
        .change("local", |m| m.roles = vec!["dev", "orchestrator"]);
    assert_eq!(api::shared_environment(&w.fake), Some(api::SHARED_WARNING));
}
