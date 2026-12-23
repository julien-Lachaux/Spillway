//! The fake data of the desktop view (`ui/`) must keep the shape of the contract types: read into
//! them and written back, it must not lose or gain a field. Needs no Node.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use spillway_common::environment::{Check, EnvironmentInfo, EnvironmentStats};
use spillway_common::repository::Repository;
use spillway_common::workspace::{ContainerUsage, LogEntry, Route, Workspace, Worktree};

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
