//! The reaction rules, from the event to the end of the pass.

use super::*;
use crate::rules::{Ended, Pass, ProjectRules};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccc";

const RULES: &str = r#"
schema_version = 1
[rules.security]
title = "Security"
on = "push"
agent = "review-security"
level = 1
instructions = "Look."
[rules.audit]
title = "Audit"
on = "push"
branches = ["*"]
run = ["make", "audit"]
[rules.review]
title = "Review"
on = "pull-request"
agent = "review-pr"
level = 1
instructions = "Review."
[rules.nightly]
title = "Nightly"
on = "schedule"
at = "11:00"
run = ["make", "nightly"]
[rules.weekly]
title = "Weekly"
on = "schedule"
at = "11:00"
agent = "fixer"
level = 1
instructions = "Update."
"#;

const DEFINITION: &str =
    "[project]\nname = \"demo\"\nremote = \"github/acme/demo\"\nsurfaces = [\"cli\"]\n";

impl World {
    /// `one` uses the runner `box`; `two` uses none. Both have the rules; `main` is at `A`.
    fn ruled() -> Self {
        let w = World::new();
        for name in ["one", "two"] {
            w.fake.change(name, |m| {
                m.rules = Some(RULES.into());
                m.definition = Some(DEFINITION.into());
                m.commit = A.into();
                m.branches_there = [("main", A)].into();
            });
        }
        w.fake.change("one", |m| m.runner = Some("box"));
        w.tick();
        w
    }

    fn request_read(&self, command: &str) -> Value {
        let request = spillway_common::request::Request {
            command: command.into(),
            actor: spillway_common::request::Actor::Unknown,
            args: serde_json::Map::new(),
        };
        api::read(&self.store, &self.fake, &request).unwrap()
    }

    fn rules(&self) -> ProjectRules {
        self.store.rules("demo").unwrap()
    }

    fn enable(&self, rule: &str, environment: &str, enabled: bool) -> Result<Value, Failure> {
        let args = json!({"project": "demo", "rule": rule, "environment": environment,
                          "enabled": enabled});
        self.request("rule.enable", args)
    }

    /// Enabled, and the forge seen once.
    fn watching(rule: &str, environment: &str) -> Self {
        let w = Self::ruled();
        w.enable(rule, environment, true).unwrap();
        w.tick();
        assert_eq!(w.rules().passes, [], "what was there starts nothing");
        w
    }

    fn push(&self, branch: &'static str, commit: &'static str) {
        for name in ["one", "two"] {
            self.fake.change(name, |m| {
                m.branches_there.insert(branch, commit);
                m.commit = m.branches_there["main"].into();
            });
        }
    }

    /// The next look at the forge.
    fn look(&self) {
        self.later(61);
        self.tick();
    }

    fn pass(&self) -> Pass {
        let passes = self.rules().passes;
        assert_eq!(passes.len(), 1, "{passes:?}");
        passes.into_iter().next().unwrap()
    }
}

fn ended(pass: &Pass) -> (Option<Ended>, Option<&str>) {
    (pass.result, pass.reason.as_deref())
}

#[test]
fn a_push_starts_a_review_whose_report_is_the_result() {
    let w = World::watching("security", "one");
    // Another branch than the base: the rule does not watch it.
    w.push("other", C);
    w.look();
    assert_eq!(w.rules().passes, []);
    w.push("main", B);
    w.look();
    let pass = w.pass();
    let id = pass.task.clone().unwrap();
    let task = w.task(&id);
    assert_eq!(
        (task.agent.as_str(), task.environment.as_str(), task.level),
        ("review-security", "one", 1)
    );
    assert!(task.instructions.starts_with("Look.\n"));
    assert!(task
        .instructions
        .contains(&format!("after {A} and up to {B}")));
    w.tick();
    let up = &w.fake.called("workspace.up")[0].1;
    assert_eq!(up["base"], B, "the commit of the event");
    w.fake
        .change("one", |m| m.log = vec!["No\u{1b} secret.".into()]);
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    let task = w.task(&id);
    assert_eq!(state(&task), (State::Done, None), "{:?}", task.log);
    assert_eq!(task.report, ["No secret."]);
    assert_eq!(task.progress.percent, 100);
    assert!(w.fake.called("workspace.tests-start").is_empty());
    w.tick();
    assert_eq!(ended(&w.pass()), (Some(Ended::Done), Some("done")));
    assert_eq!(w.fake.called("workspace.down").len(), 1);
    // The same head again starts nothing.
    w.look();
    w.pass();
}

#[test]
fn a_review_that_gives_up_is_not_handed_to_a_fixer() {
    let w = World::watching("security", "one");
    w.project(Some(2), None);
    w.push("main", B);
    w.look();
    let id = w.pass().task.unwrap();
    for _ in 0..2 {
        w.tick();
        let slug = w.task(&id).workspace.unwrap();
        w.fake.end("one", &slug, "gave-up", Some(1));
        w.tick();
    }
    let task = w.task(&id);
    let agents: Vec<_> = task.attempts.iter().map(|a| a.agent.as_str()).collect();
    assert_eq!(agents, ["review-security", "review-security"]);
    w.tick();
    let pass = w.pass();
    assert_eq!(ended(&pass), (Some(Ended::Failed), Some("task_failed")));
    assert_eq!(pass.note.as_deref(), Some("too_many_attempts"));
}

#[test]
fn a_run_goes_to_the_runner_through_the_environment_that_uses_it() {
    let w = World::watching("audit", "box");
    w.push("feature", B);
    w.look();
    let (asked, args) = w.fake.called("rule.start").remove(0);
    let pass = w.pass();
    assert_eq!(asked, "one");
    assert_eq!(
        args,
        json!({"project": "group/demo", "rule": "audit", "commit": B, "id": pass.id,
               "base": "main"})
    );
    // A newer push waits for the end of this one, and the last commit is the one that counts.
    w.push("feature", C);
    w.look();
    w.push("feature", A);
    w.look();
    assert_eq!(w.rules().passes.len(), 2);
    assert_eq!(w.fake.called("rule.start").len(), 1);
    w.fake.change("one", |m| m.run = Some("red"));
    w.later(11);
    w.tick();
    w.tick();
    let passes = w.rules().passes;
    assert_eq!(
        ended(&passes[0]),
        (Some(Ended::Failed), Some("exit_status"))
    );
    assert_eq!(passes[0].note.as_deref(), Some("exit status 3"));
    assert_eq!(w.fake.called("rule.start")[1].1["commit"], A);
}

#[test]
fn a_run_whose_command_was_not_approved_says_so() {
    let w = World::watching("audit", "box");
    w.fake.change("one", |m| {
        m.refuse.insert("rule.start", ErrorCode::CommandNotApproved);
    });
    w.push("main", B);
    w.look();
    assert_eq!(
        ended(&w.pass()),
        (Some(Ended::Failed), Some("not_approved"))
    );
}

#[test]
fn a_rule_ignores_what_was_pushed_before_it_was_enabled_even_beside_another() {
    let w = World::watching("security", "one");
    // The environments are silent while a push happens, then the second rule is enabled.
    w.fake.change("one", |m| m.down = true);
    w.fake.change("two", |m| m.down = true);
    w.push("main", B);
    w.look();
    w.later(1);
    let mut state = w.rules();
    for place in &mut state.places {
        place.reason = None;
    }
    w.store.save_rules("demo", &state).unwrap();
    w.enable("audit", "box", true).unwrap();
    w.later(1);
    w.fake.change("one", |m| m.down = false);
    w.fake.change("two", |m| m.down = false);
    w.tick();
    // The first rule was watching: it still starts.
    assert_eq!(w.pass().rule, "security");
    w.push("main", C);
    w.look();
    let audits = w.rules().passes.into_iter().filter(|p| p.rule == "audit");
    let commits: Vec<_> = audits.map(|p| p.commit.unwrap()).collect();
    assert_eq!(commits, [C]);
}

#[test]
fn a_pull_request_starts_a_review_and_one_of_a_fork_does_not() {
    let w = World::watching("review", "two");
    w.push("feature", B);
    w.fake.change("one", |m| m.pull_requests = [(7, B)].into());
    w.look();
    assert_eq!(w.task(&w.pass().task.unwrap()).environment, "two");
    // The head of the next one is on no branch of the repository.
    w.fake
        .change("one", |m| m.pull_requests = [(7, C), (8, C)].into());
    w.look();
    let passes = w.rules().passes;
    assert_eq!(passes.len(), 2, "a push on an open one is not an opening");
    assert_eq!(ended(&passes[1]), (Some(Ended::Skipped), Some("fork")));
    assert_eq!(passes[1].task, None);
}

#[test]
fn a_rule_of_an_inactive_agent_is_flagged_and_does_not_start() {
    let w = World::watching("security", "one");
    w.fake.change("one", |m| {
        m.definition = Some(format!(
            "{DEFINITION}[agents]\nreview-security = {{ enabled = false }}\n"
        ));
    });
    w.push("main", B);
    w.look();
    assert_eq!(
        w.rules().known("security").unwrap().agent_active,
        Some(false)
    );
    assert_eq!(
        ended(&w.pass()),
        (Some(Ended::Skipped), Some("agent_inactive"))
    );
    assert!(w.store.tasks().unwrap().is_empty());
}

#[test]
fn a_scheduled_rule_starts_on_time_and_a_missed_time_is_said_not_caught_up() {
    // The clock starts at 10:00.
    let w = World::watching("nightly", "box");
    w.later(3600);
    w.tick();
    let pass = w.pass();
    assert!(pass.started_at.is_some());
    assert_eq!(pass.commit.as_deref(), Some(A));
    w.fake.change("one", |m| m.run = Some("passed"));
    w.later(11);
    w.tick();
    assert_eq!(ended(&w.pass()), (Some(Ended::Done), Some("done")));
    // Three days without a look, back at noon.
    w.later(3 * 24 * 3600 + 3600);
    w.tick();
    let passes = w.rules().passes;
    assert_eq!(passes.len(), 2);
    assert_eq!(ended(&passes[1]), (Some(Ended::Skipped), Some("missed")));
    assert!(passes[1]
        .note
        .as_ref()
        .unwrap()
        .starts_with("3 not started"));
    assert_eq!(w.fake.called("rule.start").len(), 1);
}

#[test]
fn a_scheduled_agent_that_writes_makes_an_ordinary_task() {
    let w = World::watching("weekly", "one");
    w.later(3600);
    w.tick();
    let id = w.pass().task.unwrap();
    w.tick();
    let slug = w.task(&id).workspace.unwrap();
    w.fake.end("one", &slug, "done", Some(0));
    w.tick();
    let task = w.task(&id);
    assert_eq!(task.state, State::Review, "tests, then a review");
    assert_eq!(w.fake.called("workspace.tests-start").len(), 1);
    assert_eq!(w.pass().result, None, "the pass goes on with the task");
}

#[test]
fn a_rule_is_enabled_where_it_can_run_only() {
    let w = World::ruled();
    let code = |r: Result<Value, Failure>| r.unwrap_err().code;
    for (rule, environment) in [
        ("security", "box"),
        ("audit", "one"),
        ("security", "nowhere"),
        ("nobody", "one"),
    ] {
        assert_eq!(code(w.enable(rule, environment, true)), "invalid_request");
    }
    let shown = w.enable("audit", "box", true).unwrap();
    assert_eq!(
        shown["rule"]["environments"],
        json!([{"name": "box", "enabled": true, "since": "2026-12-23T10:00:00Z", "reason": null}])
    );
    // An environment that does not answer, or has no clone, cannot be chosen; what is enabled
    // there can be turned off.
    w.fake.change("one", |m| m.down = true);
    w.fake.change("two", |m| {
        m.refuse.insert("repo.list", ErrorCode::RuntimeError);
    });
    w.look();
    assert_eq!(code(w.enable("security", "one", true)), "invalid_state");
    assert_eq!(code(w.enable("security", "two", true)), "invalid_state");
    let reasons: Vec<_> = w
        .rules()
        .places
        .into_iter()
        .map(|p| (p.name, p.reason.unwrap()))
        .collect();
    assert_eq!(
        reasons,
        [
            ("box".to_string(), "unreachable".to_string()),
            ("one".into(), "unreachable".into()),
            ("two".into(), "not_cloned".into())
        ]
    );
    assert!(w.rules().error.is_some());
    assert_eq!(w.rules().rules.len(), 5, "the last known rules stay");
    w.enable("audit", "box", false).unwrap();
    assert!(w.rules().enabled.is_empty());
}

#[test]
fn a_rule_says_that_two_projects_have_the_same_name_there() {
    let w = World::ruled();
    w.fake.change("two", |m| m.namesake = true);
    w.later(301);
    w.tick();
    let places = w.rules().places;
    let two = places.iter().find(|p| p.name == "two").unwrap();
    assert_eq!(two.reason.as_deref(), Some("ambiguous"));
    let refused = w.enable("security", "two", true).unwrap_err();
    assert_eq!(refused.code, "invalid_state");
}

#[test]
fn only_the_operator_enables_a_rule() {
    let w = World::ruled();
    for actor in ["orchestrator", "acme/one@1", "unknown"] {
        let request = spillway_common::request::Request {
            command: "rule.enable".into(),
            actor: actor.parse().unwrap(),
            args: json!({"project": "demo", "rule": "security", "environment": "one",
                         "enabled": true})
            .as_object()
            .unwrap()
            .clone(),
        };
        let now = w.clock.get();
        let cx = api::Context {
            now: &now.to_string(),
            time: now,
            new_id: &|| Err("unused".into()),
            matrix: &|| Matrix::parse(MATRIX).map_err(|_| Failure::runtime("matrix")),
            environments: &w.fake,
            journal: &w.journal(),
        };
        let refused = api::mutate(&w.store, &cx, &request).unwrap_err();
        assert_eq!(refused.code, "not_permitted", "{actor}");
    }
}

#[test]
fn a_rule_turned_off_or_removed_starts_nothing_more() {
    let w = World::watching("audit", "box");
    w.fake.change("one", |m| {
        m.refuse.insert("rule.start", ErrorCode::Busy);
    });
    w.push("main", B);
    w.look();
    assert_eq!(w.pass().result, None);
    w.enable("audit", "box", false).unwrap();
    assert_eq!(ended(&w.pass()), (Some(Ended::Skipped), Some("disabled")));
    w.push("main", C);
    w.later(301);
    w.tick();
    w.pass();
    // Enabled again: what was pushed meanwhile does not count.
    w.enable("audit", "box", true).unwrap();
    w.tick();
    w.pass();
    // A file with an error has no rule, and says why.
    w.fake
        .change("one", |m| m.rules = Some(RULES.replace("push", "pish")));
    w.push("main", A);
    w.look();
    w.pass();
    let state = w.rules();
    assert!(state.rules.is_empty() && !state.problems.is_empty());
    assert!(!state.enabled.is_empty(), "the choice waits for the rule");
}

#[test]
fn an_old_environment_is_named_incompatible() {
    let w = World::ruled();
    w.fake.change("one", |m| {
        m.refuse.insert("project.refs", ErrorCode::UnknownCommand);
    });
    w.later(301);
    w.tick();
    let state = w.rules();
    let role = crate::rules::Role::Dev;
    assert_eq!(
        state.place("one", role).unwrap().reason.as_deref(),
        Some("incompatible")
    );
    assert_eq!(state.place("two", role).unwrap().reason, None);
}

#[test]
fn a_clone_behind_the_forge_is_fetched_before_its_rules_are_read() {
    let w = World::ruled();
    let fetched = |w: &World| {
        let calls = w.fake.called("project.definition");
        calls.iter().filter(|(_, a)| a["fetch"] == true).count()
    };
    assert_eq!(fetched(&w), 0);
    w.fake.change("one", |m| {
        m.branches_there.insert("main", B);
    });
    w.later(301);
    w.tick();
    assert_eq!(fetched(&w), 1);
}

#[test]
fn a_project_that_moves_starts_with_its_rules_turned_off() {
    let w = World::watching("security", "one");
    let exported = w
        .request("project.export", json!({"project": "demo"}))
        .unwrap();
    let rules = &exported["rules"];
    assert!(rules["security"]["one"].is_string(), "{rules}");
    // An exported project is left alone.
    w.push("main", B);
    w.look();
    assert_eq!(w.rules().passes, []);
    w.request("project.release", json!({"project": "demo"}))
        .unwrap();
    assert_eq!(w.rules(), ProjectRules::default());
    let args = json!({"project": "demo", "tasks": [], "rules": rules});
    // What the other orchestrator says enables nothing here.
    w.request("project.import", args).unwrap();
    w.project(None, None);
    w.tick();
    assert!(!w.rules().rules.is_empty());
    assert_eq!(w.rules().active().count(), 0);
    assert_eq!(w.rules().passes, []);
}

/// The folder of the operator account on a remote environment, played by the account of the
/// tests: its `/` is the folder of the world.
#[cfg(unix)]
mod operator_account {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use spillway_common::operator::{OperatorStore, OPERATOR_DIR};
    use spillway_common::request::{Actor, Request};

    use super::*;
    use crate::activation::{self, Switches};

    fn store(w: &World) -> OperatorStore {
        let owner = fs::metadata(w.dir.path()).unwrap().uid();
        OperatorStore::new(w.dir.path(), owner)
    }

    fn remote() -> World {
        let mut w = World::ruled();
        let folder = w.dir.path().join(OPERATOR_DIR);
        fs::create_dir_all(&folder).unwrap();
        for folder in [&folder, folder.parent().unwrap()] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        w.store.switches = Switches::Operator(Ok(store(&w)));
        w.later(1);
        w
    }

    /// Under the operator account.
    fn choose(w: &World, enabled: bool) {
        let args = json!({"project": "demo", "rule": "audit", "environment": "box",
                          "enabled": enabled});
        let request = Request {
            command: "rule.enable".into(),
            actor: Actor::Operator,
            args: args.as_object().unwrap().clone(),
        };
        activation::set(&store(w), &request, w.clock.get()).unwrap();
    }

    fn assign(w: &World) {
        let args = json!({"project": "demo", "environments": ["one", "two"]});
        w.request("project.assign", args).unwrap();
    }

    #[test]
    fn a_rule_starts_only_when_the_operator_account_enabled_it() {
        let w = remote();
        let refused = w.enable("audit", "box", true).unwrap_err();
        assert_eq!(refused.code, "not_permitted");
        // The state changed by hand: the switch, and a pass that waits.
        choose(&w, true);
        w.tick();
        w.push("main", B);
        w.fake.change("one", |m| {
            m.refuse.insert("rule.start", ErrorCode::Busy);
        });
        w.look();
        let mut forged = w.rules();
        assert_eq!(forged.passes.len(), 1);
        choose(&w, false);
        forged.enabled = [(
            "audit".into(),
            [("box".into(), "2026-12-23T10:00:00Z".into())].into(),
        )]
        .into();
        w.store.save_rules("demo", &forged).unwrap();
        assert_eq!(w.rules().active().count(), 0);
        w.fake.change("one", |m| {
            m.refuse.remove("rule.start");
        });
        let asked = w.fake.called("rule.start").len();
        w.push("main", C);
        w.later(301);
        w.tick();
        assert_eq!(ended(&w.pass()), (Some(Ended::Skipped), Some("disabled")));
        assert_eq!(w.fake.called("rule.start").len(), asked);
    }

    #[test]
    fn what_the_operator_account_enables_is_watched_within_a_minute_and_starts() {
        let w = remote();
        w.fake.change("one", |m| m.run = Some("passed"));
        // The last look planned the next one far away.
        choose(&w, true);
        w.tick();
        w.push("main", B);
        w.look();
        assert_eq!(w.fake.called("rule.start").len(), 1);
        let listed = w.request_read("rule.list");
        assert_eq!(listed["enabled_by"], "operator-account");
    }

    #[test]
    fn the_account_of_the_agents_can_always_turn_a_rule_off() {
        let w = remote();
        choose(&w, true);
        assert_eq!(w.rules().active().count(), 1);
        w.later(1);
        w.enable("audit", "box", false).unwrap();
        assert_eq!(w.rules().active().count(), 0);
        w.later(1);
        choose(&w, true);
        assert_eq!(w.rules().active().count(), 1);
    }

    #[test]
    fn a_folder_that_cannot_be_trusted_enables_nothing_and_says_why() {
        let w = remote();
        choose(&w, true);
        let folder = w.dir.path().join(OPERATOR_DIR);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(w.rules().active().count(), 0);
        let listed = w.request_read("rule.list");
        assert!(listed["projects"][0]["switches_error"].is_string());
        // Turned off meanwhile, it stays off once the folder is back.
        w.later(1);
        w.enable("audit", "box", false).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(w.rules().active().count(), 0);
    }

    #[test]
    fn a_project_taken_back_keeps_its_rules_and_one_released_does_not() {
        let w = remote();
        choose(&w, true);
        w.later(1);
        let demo = || json!({"project": "demo"});
        let exported = w.request("project.export", demo()).unwrap();
        assert!(exported["rules"]["audit"]["box"].is_string());
        assign(&w);
        assert_eq!(w.rules().active().count(), 1);
        w.request("project.export", demo()).unwrap();
        w.request("project.release", demo()).unwrap();
        w.later(1);
        assign(&w);
        w.tick();
        assert_eq!(w.rules().active().count(), 0);
    }
}

#[test]
fn the_list_and_the_runs_say_what_the_screen_shows() {
    let w = World::watching("audit", "box");
    w.fake.change("one", |m| m.run = Some("passed"));
    w.push("main", B);
    w.look();
    w.later(11);
    w.tick();
    let read = |command: &str, args: Value| {
        let request = spillway_common::request::Request {
            command: command.into(),
            actor: spillway_common::request::Actor::Unknown,
            args: args.as_object().unwrap().clone(),
        };
        api::read(&w.store, &w.fake, &request)
    };
    let list = read("rule.list", json!({"project": "demo"})).unwrap();
    let rules = list["projects"][0]["rules"].as_array().unwrap();
    let names: Vec<_> = rules.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["audit", "nightly", "review", "security", "weekly"]);
    let audit = &rules[0];
    assert_eq!(audit["role"], "runner");
    assert_eq!(audit["action"]["argv"], json!(["make", "audit"]));
    assert_eq!(audit["agent_active"], json!(null));
    assert_eq!(audit["last_pass"]["result"], "done");
    assert_eq!(
        (&audit["pass_count"], &rules[1]["pass_count"]),
        (&json!(1), &json!(0))
    );
    assert_eq!(audit["last_pass"]["event"]["branch"], "main");
    assert_eq!(audit["last_pass"]["duration_seconds"], 11);
    assert!(rules[1]["next_at"].is_string());
    assert_eq!(rules[3]["environments"].as_array().unwrap().len(), 2);
    let runs = read("rule.runs", json!({"project": "demo", "rule": "audit"})).unwrap();
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    let all = read("rule.runs", json!({})).unwrap();
    assert_eq!(all["runs"][0]["project"], "demo");
    assert_eq!(all["runs"][0]["rule"], "audit");
    assert_eq!(all["runs"][0]["id"], runs["runs"][0]["id"]);
    for (args, code) in [
        (json!({"rule": "audit"}), "invalid_request"),
        (json!({"project": "demo", "rule": "x"}), "invalid_request"),
        (
            json!({"project": "x", "rule": "audit"}),
            "project_not_assigned",
        ),
    ] {
        assert_eq!(read("rule.runs", args).unwrap_err().code, code);
    }
}

#[test]
fn a_rule_starts_nothing_while_its_project_is_stopped() {
    let w = World::watching("security", "one");
    let demo = || json!({"project": "demo"});
    w.request("project.stop", demo()).unwrap();
    let asked = w.fake.called("project.refs").len();
    w.push("main", B);
    w.look();
    assert_eq!(w.rules().passes, []);
    assert_eq!(w.fake.called("project.refs").len(), asked);
    // As after a stop of `serve`: the last push made meanwhile is seen.
    w.request("project.start", demo()).unwrap();
    w.look();
    assert_eq!(w.rules().passes.len(), 1);
}
