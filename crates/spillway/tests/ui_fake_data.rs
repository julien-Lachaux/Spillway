//! The fake data of the desktop view (`ui/`) must keep the shape of the contract types: read into
//! them and written back, it must not lose or gain a field. Needs no Node.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use spillway_common::environment::{Check, EnvironmentInfo, EnvironmentStats};
use spillway_common::group::Group;
use spillway_common::repository::Repository;
use spillway_common::workspace::{ContainerUsage, LogEntry, Route, Workspace, Worktree};
use spillway_ui_data::{attention, groups, projects, Onsets, Snapshot, Thresholds, Tracked};

const FAKE: &str = include_str!("../ui/src/data/fake.json");

fn round_trip<T: DeserializeOwned + Serialize>(value: &Value) {
    let typed: T = serde_json::from_value(value.clone()).expect("a contract value");
    assert_eq!(&serde_json::to_value(typed).unwrap(), value);
}

#[test]
fn the_fake_data_of_the_view_follows_the_contract() {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let environments = fake["environments"].as_array().unwrap();
    let (mut infos, mut workspaces) = (0, 0);
    for environment in environments {
        if !environment["info"].is_null() {
            round_trip::<EnvironmentInfo>(&environment["info"]);
            infos += 1;
        }
        if !environment["stats"].is_null() {
            round_trip::<EnvironmentStats>(&environment["stats"]);
        }
        if let Some(checks) = environment["checks"].as_array() {
            checks.iter().for_each(round_trip::<Check>);
        }
        if let Some(list) = environment["repositories"].as_array() {
            list.iter().for_each(round_trip::<Repository>);
        }
        if let Some(list) = environment["groups"].as_array() {
            list.iter().for_each(round_trip::<Group>);
        }
        if let Some(list) = environment["workspaces"].as_array() {
            list.iter().for_each(round_trip::<Workspace>);
            workspaces += list.len();
        }
    }
    assert!(infos > 0 && workspaces > 0);
    for list in fake["worktrees"].as_object().unwrap().values() {
        list.as_array()
            .unwrap()
            .iter()
            .for_each(round_trip::<Worktree>);
    }
    for list in fake["containers"].as_object().unwrap().values() {
        list.as_array()
            .unwrap()
            .iter()
            .for_each(round_trip::<ContainerUsage>);
    }
    for list in fake["logs"].as_object().unwrap().values() {
        list.as_array()
            .unwrap()
            .iter()
            .for_each(round_trip::<LogEntry>);
    }
    for list in fake["routes"].as_object().unwrap().values() {
        list.as_array()
            .unwrap()
            .iter()
            .for_each(round_trip::<Route>);
    }
}

/// What the fake client answers for `attention`, `projects` and `groups`: the view computes none.
/// `SPILLWAY_UPDATE_FIXTURES=1 cargo test -p spillway --test ui_fake_data` writes it again.
#[test]
fn the_derived_data_of_the_view_is_what_the_core_computes() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/ui/src/data/derived.json");
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let environments: Vec<Snapshot> = serde_json::from_value(fake["environments"].clone()).unwrap();
    let tasks: Vec<Tracked> = serde_json::from_value(fake["tasks"].clone()).unwrap();
    let issues = attention(
        &environments,
        &tasks,
        Thresholds::default(),
        &mut Onsets::new(),
        "2026-12-23T08:00:00Z",
    );
    let computed = serde_json::json!({"attention": issues, "projects": projects(&environments),
        "groups": groups(&environments)});
    if std::env::var_os("SPILLWAY_UPDATE_FIXTURES").is_some() {
        let text = serde_json::to_string_pretty(&computed).unwrap() + "\n";
        std::fs::write(path, text).unwrap();
    }
    let written: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(written, computed);
}

#[test]
fn the_fake_tasks_and_journal_follow_the_orchestrator_and_journal_types() {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let tasks = fake["tasks"].as_array().unwrap();
    assert!(!tasks.is_empty());
    for tracked in tasks {
        round_trip::<spillway_orchestrator::task::Task>(&tracked["task"]);
    }
    let journal = fake["journal"].as_array().unwrap();
    assert!(!journal.is_empty());
    for line in journal.iter().filter(|l| l.get("entry").is_some()) {
        assert_eq!(line["at"], line["entry"]["at"]);
        round_trip::<spillway_log::event::Event>(&line["entry"]);
        let entry: spillway_log::event::Event =
            serde_json::from_value(line["entry"].clone()).unwrap();
        entry.validate().unwrap();
    }
}

#[test]
fn the_fake_events_and_notices_follow_the_data_core() {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let journal = fake["journal"].as_array().unwrap();
    let mut events = 0;
    for line in journal.iter().filter(|l| l.get("event").is_some()) {
        round_trip::<spillway_ui_data::Fact>(&line["event"]);
        events += 1;
    }
    assert!(events > 0);
    let notices = fake["notices"].as_array().unwrap();
    assert!(!notices.is_empty());
    for notice in notices {
        round_trip::<spillway_ui_data::Notice>(notice);
    }
}

#[test]
fn the_fake_rules_and_agents_follow_the_orchestrator_and_the_catalogue() {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let mut known = 0;
    for project in fake["rules"].as_array().unwrap() {
        let mut listed = project.clone();
        listed.as_object_mut().unwrap().remove("orchestrator");
        round_trip::<spillway_orchestrator::rules::Listed>(&listed);
        known += project["rules"].as_array().unwrap().len();
    }
    assert!(known > 0);
    for runs in fake["rule_runs"].as_object().unwrap().values() {
        let runs = runs.as_array().unwrap();
        runs.iter()
            .for_each(round_trip::<spillway_orchestrator::rules::ShownPass>);
    }
    let agents = spillway_project::catalog::keys().agents;
    for project in fake["agents"].as_object().unwrap().values() {
        let listed = project["agents"].as_array().unwrap();
        assert!(listed.iter().map(|a| &a["key"]).eq(agents.iter()));
    }
}
