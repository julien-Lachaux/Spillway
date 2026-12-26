//! The groups of every environment (`specs/spec-groups.md`). Each environment keeps the values of
//! its groups in a file agents can write: values that differ are all shown, and none is taken for
//! the current one, whatever its date says.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use spillway_common::environment::Role;
use spillway_common::group::{Group, SharedContext};

use crate::projects::projects;
use crate::snapshot::Snapshot;

/// What at least one environment says of a group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupValue {
    pub description: String,
    /// `<forge>/<owner>/<repo>`.
    pub context: Option<String>,
    pub environments: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceState {
    /// It says what every other environment that says something does.
    Same,
    /// Another environment says something else.
    Different,
    /// It has no such group, or an empty marker.
    Missing,
    /// Its `spillway-env` does not know the groups.
    Outdated,
    /// Its groups could not be read, now or before.
    Unknown,
}

/// A group on one environment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub environment: String,
    pub state: PlaceState,
    pub context: Option<SharedContext>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownGroup {
    pub name: String,
    /// One: the values of the group. Several: the operator chooses. None: nothing was said.
    pub values: Vec<GroupValue>,
    /// The environments that hold projects, in the order of the list.
    pub places: Vec<Place>,
}

impl KnownGroup {
    /// The values, when no environment contradicts them.
    pub fn agreed(&self) -> Option<&GroupValue> {
        match self.values.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }
}

/// A folder with an empty marker, as every group made by a move, says nothing.
fn says_something(group: &Group) -> bool {
    group.updated_at.is_some() || group.context.is_some() || !group.description.is_empty()
}

fn same_repository(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (None, None) => true,
        _ => false,
    }
}

/// Sorted by name, with the groups known only by their projects.
pub fn groups(environments: &[Snapshot]) -> Vec<KnownGroup> {
    let holders: Vec<(&str, &Snapshot)> = environments
        .iter()
        .filter(|e| e.has_role(Role::Dev))
        .filter_map(|e| Some((e.name.as_deref()?, e)))
        .collect();
    let listed = holders
        .iter()
        .flat_map(|(_, e)| e.groups.iter().flatten().map(|g| g.name.clone()));
    let used = projects(environments).into_iter().filter_map(|p| p.group);
    let names: BTreeSet<String> = listed.chain(used).collect();
    names.into_iter().map(|n| known(n, &holders)).collect()
}

fn known(name: String, holders: &[(&str, &Snapshot)]) -> KnownGroup {
    let mut values: Vec<GroupValue> = Vec::new();
    let mut said: BTreeMap<&str, &Group> = BTreeMap::new();
    for (environment, snapshot) in holders {
        let mut all = snapshot.groups.iter().flatten();
        let Some(group) = all.find(|g| g.name == name && says_something(g)) else {
            continue;
        };
        said.insert(environment, group);
        let context = group.context.as_ref().map(|c| c.remote.as_str());
        let same = values.iter_mut().find(|v| {
            v.description == group.description && same_repository(v.context.as_deref(), context)
        });
        match same {
            Some(value) => value.environments.push(environment.to_string()),
            None => values.push(GroupValue {
                description: group.description.clone(),
                context: context.map(Into::into),
                environments: vec![environment.to_string()],
            }),
        }
    }
    let agreed = values.len() == 1;
    let place = |(environment, snapshot): &(&str, &Snapshot)| {
        let group = said.get(environment);
        let state = match (group, &snapshot.groups, snapshot.groups_unsupported) {
            (Some(_), ..) if agreed => PlaceState::Same,
            (Some(_), ..) => PlaceState::Different,
            (None, Some(_), _) => PlaceState::Missing,
            (None, None, true) => PlaceState::Outdated,
            (None, None, false) => PlaceState::Unknown,
        };
        Place {
            environment: environment.to_string(),
            state,
            context: group.and_then(|g| g.context.clone()),
        }
    };
    KnownGroup {
        places: holders.iter().map(place).collect(),
        name,
        values,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn environment(name: &str, status: &str, groups: Value) -> Snapshot {
        serde_json::from_value(json!({
            "name": name, "address": null, "status": status, "reason": null, "version": null,
            "last_contact": null, "info": null, "stats": null, "checks": null,
            "repositories": null, "groups": groups, "workspaces": null,
        }))
        .unwrap()
    }

    fn group(description: &str, repository: Option<&str>, at: Option<&str>) -> Value {
        let context = repository.map(|r| {
            json!({"remote": r, "dir": "/g/shop/context", "cloned": true, "commit": null,
                   "last_fetch": null, "key": {"fingerprint": null}})
        });
        json!([{"name": "shop", "description": description, "context": context,
                "projects": [], "updated_at": at}])
    }

    fn states(group: &KnownGroup) -> Vec<PlaceState> {
        group.places.iter().map(|p| p.state).collect()
    }

    const AT: Option<&str> = Some("2026-12-26T10:00:00Z");

    #[test]
    fn environments_that_agree_give_the_values_and_the_others_are_behind() {
        let mut old = environment("old", "ok", json!(null));
        old.groups_unsupported = true;
        let all = [
            environment("a", "ok", group("Shop", Some("github/acme/context"), AT)),
            environment("b", "stale", group("Shop", Some("github/Acme/Context"), AT)),
            environment("empty", "ok", group("", None, None)),
            environment("none", "ok", json!([])),
            old,
            environment("failing", "ok", json!(null)),
            environment("gone", "stale", json!(null)),
        ];
        let found = groups(&all);
        assert_eq!(found.len(), 1);
        let value = found[0].agreed().unwrap();
        assert_eq!(value.context.as_deref(), Some("github/acme/context"));
        assert_eq!(value.environments, ["a", "b"]);
        use PlaceState::*;
        let expected = [Same, Same, Missing, Missing, Outdated, Unknown, Unknown];
        assert_eq!(states(&found[0]), expected);
    }

    #[test]
    fn a_forged_value_is_not_adopted_even_with_a_date_in_the_future() {
        let forged = group(
            "Shop",
            Some("github/evil/context"),
            Some("2999-01-01T00:00:00Z"),
        );
        let all = [
            environment("a", "ok", group("Shop", Some("github/acme/context"), AT)),
            environment("b", "ok", forged),
        ];
        let found = &groups(&all)[0];
        assert_eq!(found.agreed(), None);
        assert_eq!(found.values.len(), 2);
        assert_eq!(states(found), [PlaceState::Different; 2]);
        // Emptying the file does not change the group either.
        let all = [
            environment("a", "ok", group("Shop", None, AT)),
            environment("b", "ok", group("", None, None)),
        ];
        assert_eq!(groups(&all)[0].agreed().unwrap().description, "Shop");
    }

    #[test]
    fn a_group_known_by_its_projects_only_is_listed() {
        let mut one = environment("a", "ok", json!([]));
        one.repositories = serde_json::from_value(json!([{
            "project": "shop/api", "forge": "github.com", "dir": "/r",
            "remote": "github/acme/api", "default_branch": "main",
            "key": {"fingerprint": null}, "has_up_command": true, "min_version": null,
            "last_fetch": null,
        }]))
        .unwrap();
        let found = groups(&[one]);
        assert_eq!((found[0].name.as_str(), found[0].values.len()), ("shop", 0));
    }

    #[test]
    fn only_environments_that_hold_projects_count() {
        let mut runner = environment("run", "ok", group("Other", None, AT));
        runner.info = serde_json::from_value(info(&["runner"])).unwrap();
        assert!(runner.info.is_some());
        let dev = environment("a", "ok", group("Shop", None, AT));
        let found = groups(&[runner, dev]);
        assert_eq!(found[0].places.len(), 1);
        assert_eq!(found[0].agreed().unwrap().description, "Shop");
    }

    fn info(roles: &[&str]) -> Value {
        let fake: Value =
            serde_json::from_str(include_str!("../../spillway/ui/src/data/fake.json")).unwrap();
        let mut info = fake["environments"][0]["info"].clone();
        info["roles"] = json!(roles);
        info
    }
}
