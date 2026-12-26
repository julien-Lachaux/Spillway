//! The rulesets of a repository against what its definition expects
//! (`specs/spec-project-definition.md`, "Expected GitHub settings"). Nothing here talks to GitHub.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway_project::definition::{GithubRule, GithubSettings, PullRequestRule, ReviewChecks};
use spillway_routing::plain;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    /// Active, and the same as expected.
    Ok,
    /// Active, but different.
    Gap,
    /// There, but not enforced.
    Off,
    Missing,
    /// On GitHub, not in the definition.
    Extra,
}

/// One thing that is compared, both sides in the same words. `null`: the ruleset is not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Point {
    pub field: String,
    pub expected: Value,
    pub actual: Value,
    pub same: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Compared {
    pub name: String,
    pub state: State,
    /// What it covers: `branch`, `tag` or another target of GitHub.
    pub target: String,
    /// As expected when it is, else as GitHub has it.
    pub covers: Vec<String>,
    /// Its number on GitHub, for its page.
    pub id: Option<u64>,
    /// Set by the organisation, not by the repository.
    pub inherited: bool,
    pub points: Vec<Point>,
}

/// A ruleset of GitHub in the words of the definition.
struct Actual {
    id: Option<u64>,
    enforced: bool,
    inherited: bool,
    target: String,
    /// But for `reviews`, that `checks` says in more detail.
    rule: GithubRule,
    /// Every status check it requires, those of the project included.
    checks: Vec<String>,
    /// What the definition has no word for: never taken as compliant.
    others: BTreeSet<String>,
}

/// Which of the two reviews are among `checks`, and the checks that are the project's own.
fn sorted(checks: &[String], both: &ReviewChecks) -> (Vec<String>, Vec<String>) {
    let review = |name: &String| both.names().contains(&name.as_str());
    checks.iter().cloned().partition(review)
}

impl Actual {
    fn covers(&self) -> &[String] {
        match self.target.as_str() {
            "tag" => &self.rule.tags,
            _ => &self.rule.branches,
        }
    }

    fn read(found: &Value) -> Option<Self> {
        let target = found["target"].as_str().unwrap_or("branch").to_string();
        let names = |list: &Value| -> Vec<String> {
            let list = list.as_array().into_iter().flatten();
            list.filter_map(Value::as_str)
                .map(|name| {
                    let short = ["refs/heads/", "refs/tags/"]
                        .iter()
                        .find_map(|prefix| name.strip_prefix(prefix));
                    plain(short.unwrap_or(name))
                })
                .collect()
        };
        let conditions = &found["conditions"]["ref_name"];
        let mut rule = GithubRule {
            name: plain(found["name"].as_str()?),
            except: names(&conditions["exclude"]),
            ..GithubRule::default()
        };
        let covered = names(&conditions["include"]);
        if target == "tag" {
            rule.tags = covered;
        } else {
            rule.branches = covered;
        }
        let mut checks = Vec::new();
        let mut others = BTreeSet::new();
        // Another condition than the names narrows what is covered.
        for (name, _) in found["conditions"].as_object().into_iter().flatten() {
            if name != "ref_name" {
                others.insert(plain(name));
            }
        }
        for one in found["rules"].as_array()? {
            let parameters = &one["parameters"];
            let on = |name: &str| parameters[name] == true;
            match one["type"].as_str()? {
                "creation" => rule.block_creation = true,
                "update" => rule.block_update = true,
                "deletion" => rule.block_deletion = true,
                "non_fast_forward" => rule.block_force_push = true,
                "required_linear_history" => rule.linear_history = true,
                "required_signatures" => rule.signed_commits = true,
                "required_status_checks" => {
                    let required = parameters["required_status_checks"].as_array();
                    checks.extend(
                        required
                            .into_iter()
                            .flatten()
                            .filter_map(|check| check["context"].as_str())
                            .map(plain),
                    );
                }
                "pull_request" => {
                    let all = PullRequestRule::default();
                    let methods = names(&parameters["allowed_merge_methods"]);
                    rule.pull_request = Some(PullRequestRule {
                        approvals: parameters["required_approving_review_count"]
                            .as_u64()
                            .unwrap_or(0),
                        dismiss_stale_approvals: on("dismiss_stale_reviews_on_push"),
                        code_owners: on("require_code_owner_review"),
                        last_push_approval: on("require_last_push_approval"),
                        resolved_threads: on("required_review_thread_resolution"),
                        merge_methods: if methods.is_empty() {
                            all.merge_methods
                        } else {
                            methods
                        },
                    });
                }
                other => {
                    others.insert(plain(other));
                }
            }
        }
        Some(Self {
            id: found["id"].as_u64(),
            enforced: found["enforcement"] == "active",
            inherited: found["source_type"]
                .as_str()
                .is_some_and(|s| s != "Repository"),
            target,
            rule,
            checks,
            others,
        })
    }
}

/// A set of names: neither the order nor a repetition is a difference.
fn set(names: &[String]) -> Value {
    json!(names.iter().collect::<BTreeSet<_>>())
}

/// Names of branches or tags, `~DEFAULT_BRANCH` being the branch it stands for.
fn covered(names: &[String], default_branch: &str) -> Value {
    let named: Vec<String> = names
        .iter()
        .map(|name| match name.as_str() {
            "~DEFAULT_BRANCH" => default_branch.to_string(),
            _ => name.clone(),
        })
        .collect();
    set(&named)
}

/// What a ruleset says, field by field, in the order it is shown. The same fields on both sides.
fn facts(
    rule: &GithubRule,
    target: &str,
    checks: &[String],
    others: &BTreeSet<String>,
    both: &ReviewChecks,
    default_branch: &str,
) -> Vec<(&'static str, Value)> {
    let names = if target == "tag" {
        &rule.tags
    } else {
        &rule.branches
    };
    let pull = rule.pull_request.as_ref();
    let (reviews, own) = sorted(checks, both);
    let of_pull = |read: fn(&PullRequestRule) -> Value| pull.map_or(Value::Null, read);
    vec![
        ("target", json!(target)),
        ("covers", covered(names, default_branch)),
        ("except", covered(&rule.except, default_branch)),
        ("pull_request", json!(pull.is_some())),
        ("approvals", of_pull(|p| json!(p.approvals))),
        (
            "dismiss_stale_approvals",
            of_pull(|p| json!(p.dismiss_stale_approvals)),
        ),
        ("code_owners", of_pull(|p| json!(p.code_owners))),
        (
            "last_push_approval",
            of_pull(|p| json!(p.last_push_approval)),
        ),
        ("resolved_threads", of_pull(|p| json!(p.resolved_threads))),
        ("merge_methods", of_pull(|p| set(&p.merge_methods))),
        ("reviews", set(&reviews)),
        ("checks", set(&own)),
        ("block_creation", json!(rule.block_creation)),
        ("block_update", json!(rule.block_update)),
        ("block_deletion", json!(rule.block_deletion)),
        ("block_force_push", json!(rule.block_force_push)),
        ("linear_history", json!(rule.linear_history)),
        ("signed_commits", json!(rule.signed_commits)),
        ("others", json!(others)),
    ]
}

/// Nothing to say about it: off, empty, or not there.
fn blank(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

/// What both sides say. A field neither side uses is left out, and so is a merge method that
/// says "all" on both.
fn points(
    expected: Option<Vec<(&'static str, Value)>>,
    actual: Option<Vec<(&'static str, Value)>>,
) -> Vec<Point> {
    let fields: Vec<&'static str> = expected
        .iter()
        .chain(&actual)
        .next()
        .into_iter()
        .flatten()
        .map(|(field, _)| *field)
        .collect();
    let of = |side: &Option<Vec<(&'static str, Value)>>, index: usize| {
        side.as_ref()
            .map_or(Value::Null, |all| all[index].1.clone())
    };
    let all_methods = set(&PullRequestRule::default().merge_methods);
    fields
        .into_iter()
        .enumerate()
        .map(|(index, field)| {
            let (mut expected, actual) = (of(&expected, index), of(&actual, index));
            // The project's own checks are shown, not judged.
            let own = field == "checks";
            if own {
                expected = Value::Null;
            }
            Point {
                same: own || expected == actual,
                field: field.into(),
                expected,
                actual,
            }
        })
        .filter(|p| !(blank(&p.expected) && blank(&p.actual)))
        .filter(|p| p.field != "target" || !p.same)
        .filter(|p| {
            let usual = |side: &Value| *side == all_methods || side.is_null();
            p.field != "merge_methods" || !(usual(&p.expected) && usual(&p.actual))
        })
        .collect()
}

/// Every expected ruleset, then those GitHub has besides. `found` holds the rulesets as GitHub
/// details them; one that cannot be read is an error, never left out.
pub(crate) fn compare(
    expected: &GithubSettings,
    found: &[Value],
    default_branch: &str,
) -> Option<Vec<Compared>> {
    let mut actual: Vec<Actual> = found.iter().map(Actual::read).collect::<Option<_>>()?;
    // Of two with the same name, the one of the repository, then the one that is enforced.
    actual.sort_by_key(|a| (a.inherited, !a.enforced));
    let none = BTreeSet::new();
    let mut all = Vec::new();
    for rule in &expected.rules {
        let target = if rule.tags.is_empty() {
            "branch"
        } else {
            "tag"
        };
        let reviews: Vec<String> = match rule.reviews {
            true => expected.reviews.names().map(String::from).into(),
            false => vec![],
        };
        let wanted = facts(
            rule,
            target,
            &reviews,
            &none,
            &expected.reviews,
            default_branch,
        );
        let position = actual.iter().position(|a| a.rule.name == rule.name);
        let there = position.map(|at| actual.remove(at));
        let points = points(
            Some(wanted),
            there.as_ref().map(|a| {
                facts(
                    &a.rule,
                    &a.target,
                    &a.checks,
                    &a.others,
                    &expected.reviews,
                    default_branch,
                )
            }),
        );
        let state = match &there {
            None => State::Missing,
            Some(a) if !a.enforced => State::Off,
            Some(_) if points.iter().all(|p| p.same) => State::Ok,
            Some(_) => State::Gap,
        };
        let names = if target == "tag" {
            &rule.tags
        } else {
            &rule.branches
        };
        all.push(Compared {
            name: rule.name.clone(),
            state,
            target: target.into(),
            covers: names.clone(),
            id: there.as_ref().and_then(|a| a.id),
            inherited: there.is_some_and(|a| a.inherited),
            points,
        });
    }
    all.extend(actual.into_iter().map(|a| Compared {
        name: a.rule.name.clone(),
        state: State::Extra,
        target: plain(&a.target),
        covers: a.covers().to_vec(),
        id: a.id,
        inherited: a.inherited,
        points: points(
            None,
            Some(facts(
                &a.rule,
                &a.target,
                &a.checks,
                &a.others,
                &expected.reviews,
                default_branch,
            )),
        ),
    }));
    Some(all)
}

/// The file GitHub imports (*New ruleset*, *Import a ruleset*), nobody bypassing the ruleset.
pub(crate) fn import_file(rule: &GithubRule, reviews: &ReviewChecks) -> Value {
    let (target, names, prefix) = if rule.tags.is_empty() {
        ("branch", &rule.branches, "refs/heads/")
    } else {
        ("tag", &rule.tags, "refs/tags/")
    };
    let full = |names: &[String]| -> Vec<String> {
        names
            .iter()
            .map(|name| match name.as_str() {
                "~DEFAULT_BRANCH" | "~ALL" => name.clone(),
                _ => format!("{prefix}{name}"),
            })
            .collect()
    };
    let mut rules: Vec<Value> = [
        ("creation", rule.block_creation),
        ("update", rule.block_update),
        ("deletion", rule.block_deletion),
        ("non_fast_forward", rule.block_force_push),
        ("required_linear_history", rule.linear_history),
        ("required_signatures", rule.signed_commits),
    ]
    .iter()
    .filter(|(_, on)| *on)
    .map(|(kind, _)| {
        let mut one = Map::from_iter([("type".to_string(), json!(kind))]);
        if *kind == "update" {
            one.insert(
                "parameters".into(),
                json!({"update_allows_fetch_and_merge": false}),
            );
        }
        Value::Object(one)
    })
    .collect();
    if let Some(pull) = &rule.pull_request {
        rules.push(json!({"type": "pull_request", "parameters": {
            "required_approving_review_count": pull.approvals,
            "dismiss_stale_reviews_on_push": pull.dismiss_stale_approvals,
            "require_code_owner_review": pull.code_owners,
            "require_last_push_approval": pull.last_push_approval,
            "required_review_thread_resolution": pull.resolved_threads,
            "allowed_merge_methods": pull.merge_methods,
        }}));
    }
    if rule.reviews {
        let checks = reviews.names().map(|name| json!({"context": name}));
        rules.push(json!({"type": "required_status_checks", "parameters": {
            "strict_required_status_checks_policy": false,
            "do_not_enforce_on_create": false,
            "required_status_checks": checks,
        }}));
    }
    json!({
        "name": rule.name,
        "target": target,
        "enforcement": "active",
        "conditions": {"ref_name": {"include": full(names), "exclude": full(&rule.except)}},
        "rules": rules,
        "bypass_actors": [],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    fn both() -> ReviewChecks {
        ReviewChecks {
            security: "ci / audit".into(),
            ..ReviewChecks::default()
        }
    }

    fn expecting(rules: &[GithubRule]) -> GithubSettings {
        GithubSettings {
            rules: rules.into(),
            reviews: both(),
            ..GithubSettings::default()
        }
    }

    fn review() -> GithubRule {
        GithubRule {
            name: "Review".into(),
            branches: names(&["main", "develop"]),
            pull_request: Some(PullRequestRule {
                approvals: 1,
                ..PullRequestRule::default()
            }),
            reviews: true,
            block_deletion: true,
            block_force_push: true,
            ..GithubRule::default()
        }
    }

    fn tags() -> GithubRule {
        GithubRule {
            name: "Tags".into(),
            tags: names(&["v*"]),
            block_deletion: true,
            ..GithubRule::default()
        }
    }

    /// As GitHub gives back an imported ruleset: more fields, another order.
    fn on_github(rule: &GithubRule) -> Value {
        let mut found = import_file(rule, &both());
        found["id"] = json!(12);
        found["source_type"] = json!("Repository");
        found.as_object_mut().unwrap().remove("bypass_actors");
        found["rules"].as_array_mut().unwrap().reverse();
        for one in found["rules"].as_array_mut().unwrap() {
            if one["type"] == "pull_request" {
                let parameters = &mut one["parameters"];
                parameters["required_reviewers"] = json!([]);
                parameters["require_extra_approval_for_unattributed_changes"] = json!(true);
            }
            if let Some(checks) = one["parameters"]["required_status_checks"].as_array_mut() {
                checks.reverse();
                checks[0]["integration_id"] = json!(15368);
            }
        }
        found
    }

    fn one(expected: &GithubRule, found: Value) -> Compared {
        let mut all =
            compare(&expecting(std::slice::from_ref(expected)), &[found], "main").unwrap();
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    fn differing(compared: &Compared) -> Vec<&str> {
        let points = compared.points.iter().filter(|p| !p.same);
        points.map(|p| p.field.as_str()).collect()
    }

    #[test]
    fn what_was_imported_is_compliant_whatever_github_adds_or_reorders() {
        for rule in [
            review(),
            tags(),
            GithubRule {
                name: "All".into(),
                branches: names(&["~ALL"]),
                except: names(&["tmp/*"]),
                reviews: true,
                block_creation: true,
                block_update: true,
                linear_history: true,
                signed_commits: true,
                pull_request: Some(PullRequestRule {
                    code_owners: true,
                    merge_methods: names(&["squash"]),
                    ..PullRequestRule::default()
                }),
                ..GithubRule::default()
            },
        ] {
            let found = one(&rule, on_github(&rule));
            assert_eq!(found.state, State::Ok, "{found:?}");
            assert_eq!(found.id, Some(12));
        }
    }

    #[test]
    fn each_difference_is_named_stricter_ones_included() {
        let mut found = on_github(&review());
        found["conditions"]["ref_name"]["include"] = json!(["refs/heads/main"]);
        for one in found["rules"].as_array_mut().unwrap() {
            if one["type"] == "required_status_checks" {
                one["parameters"]["required_status_checks"] =
                    json!([{"context": "spillway/review-code"}]);
            }
        }
        let gap = one(&review(), found);
        assert_eq!(gap.state, State::Gap);
        assert_eq!(differing(&gap), ["covers", "reviews"]);
        let covers = &gap.points[0];
        assert_eq!(covers.expected, json!(["develop", "main"]));
        assert_eq!(covers.actual, json!(["main"]));
    }

    #[test]
    fn the_checks_of_the_project_are_shown_and_not_judged() {
        let mut found = on_github(&review());
        for one in found["rules"].as_array_mut().unwrap() {
            if let Some(checks) = one["parameters"]["required_status_checks"].as_array_mut() {
                checks.push(json!({"context": "build"}));
                one["parameters"]["strict_required_status_checks_policy"] = json!(true);
            }
        }
        let same = one(&review(), found.clone());
        assert_eq!(same.state, State::Ok);
        let own = same.points.iter().find(|p| p.field == "checks").unwrap();
        assert_eq!(
            (&own.expected, &own.actual),
            (&Value::Null, &json!(["build"]))
        );
        // Reviews that are not expected are a difference, as anything stricter.
        let without = GithubRule {
            reviews: false,
            ..review()
        };
        assert_eq!(differing(&one(&without, found)), ["reviews"]);
        // They are not in the file to import.
        let file = import_file(&review(), &both()).to_string();
        assert!(
            file.contains("spillway/review-code")
                && file.contains("ci / audit")
                && !file.contains("build")
        );
        assert!(!import_file(&without, &both())
            .to_string()
            .contains("required_status_checks"));
    }

    #[test]
    fn a_rule_the_definition_has_no_word_for_is_never_compliant() {
        let mut found = on_github(&tags());
        let rules = found["rules"].as_array_mut().unwrap();
        rules.push(json!({"type": "tag_name_pattern", "parameters": {}}));
        assert_eq!(differing(&one(&tags(), found)), ["others"]);
        // Nor another target under the same name.
        let mut found = on_github(&tags());
        found["target"] = json!("branch");
        assert_eq!(one(&tags(), found).state, State::Gap);
    }

    #[test]
    fn a_ruleset_that_is_not_enforced_is_off_even_when_it_is_the_same() {
        for enforcement in ["disabled", "evaluate"] {
            let mut found = on_github(&tags());
            found["enforcement"] = json!(enforcement);
            assert_eq!(one(&tags(), found).state, State::Off);
        }
    }

    #[test]
    fn missing_and_extra_rulesets_have_one_side_only() {
        let mut other = on_github(&tags());
        other["name"] = json!("old\u{1b}[2J");
        let all = compare(&expecting(&[tags()]), &[other], "main").unwrap();
        assert_eq!(all[0].state, State::Missing);
        assert_eq!(all[0].id, None);
        assert!(all[0].points.iter().all(|p| p.actual.is_null() && !p.same));
        assert_eq!(all[1].state, State::Extra);
        assert_eq!(all[1].covers, ["v*"]);
        assert!(!all[1].name.contains('\u{1b}'));
        assert!(all[1].points.iter().all(|p| p.expected.is_null()));
    }

    #[test]
    fn the_default_branch_and_its_name_are_the_same() {
        let rule = GithubRule {
            tags: vec![],
            branches: names(&["~DEFAULT_BRANCH"]),
            ..tags()
        };
        let mut found = on_github(&rule);
        found["conditions"]["ref_name"]["include"] = json!(["refs/heads/main"]);
        assert_eq!(one(&rule, found.clone()).state, State::Ok);
        let elsewhere = compare(&expecting(&[rule]), &[found], "develop").unwrap();
        assert_eq!(elsewhere[0].state, State::Gap);
    }

    #[test]
    fn the_ruleset_of_the_repository_comes_before_one_of_the_organisation() {
        let mut inherited = on_github(&tags());
        inherited["source_type"] = json!("Organization");
        let all = compare(
            &expecting(&[tags()]),
            &[inherited, on_github(&tags())],
            "main",
        )
        .unwrap();
        let read: Vec<_> = all.iter().map(|c| (c.state, c.inherited)).collect();
        assert_eq!(read, [(State::Ok, false), (State::Extra, true)]);
    }

    #[test]
    fn an_answer_that_is_not_understood_is_no_comparison() {
        for bad in [
            json!({}),
            json!({"name": "a"}),
            json!({"name": "a", "rules": [{}]}),
        ] {
            assert_eq!(compare(&expecting(&[]), &[bad], "main"), None);
        }
    }

    #[test]
    fn the_file_to_import_is_an_active_ruleset_without_bypass() {
        assert_eq!(
            import_file(&tags(), &both()),
            json!({"name": "Tags", "target": "tag", "enforcement": "active",
                "conditions": {"ref_name": {"include": ["refs/tags/v*"], "exclude": []}},
                "rules": [{"type": "deletion"}], "bypass_actors": []})
        );
    }
}
