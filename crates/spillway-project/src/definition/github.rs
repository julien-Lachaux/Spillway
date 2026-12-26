//! What a project expects of its repository on GitHub: the `github` table of the definition.
//! Nothing here talks to GitHub: the client reads it and compares.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;
use toml_edit::{DocumentMut, InlineTable, Item, Table};

use super::isolation::set;
use super::{validate_toml, Level, Problem, Report, Severity, DEFINITION_PATH};

/// The `github` table. Empty when the project expects nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GithubSettings {
    pub default_branch: Option<String>,
    pub reviews: ReviewChecks,
    pub rules: Vec<GithubRule>,
}

/// The status checks of the two reviews every project requires, by their name on GitHub. The CI of
/// the project reports them; every other check is the project's own business.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ReviewChecks {
    /// The review of the pull request.
    pub code: String,
    /// The separate review of its security.
    pub security: String,
}

impl ReviewChecks {
    pub fn names(&self) -> [&str; 2] {
        [&self.code, &self.security]
    }
}

impl Default for ReviewChecks {
    fn default() -> Self {
        Self {
            code: "spillway/review-code".into(),
            security: "spillway/review-security".into(),
        }
    }
}

/// One ruleset, expected active.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GithubRule {
    pub name: String,
    /// Exactly one of `branches` and `tags` is not empty.
    pub branches: Vec<String>,
    pub tags: Vec<String>,
    pub except: Vec<String>,
    pub pull_request: Option<PullRequestRule>,
    /// The two `ReviewChecks` must pass before the merge.
    pub reviews: bool,
    pub block_creation: bool,
    pub block_update: bool,
    pub block_deletion: bool,
    pub block_force_push: bool,
    pub linear_history: bool,
    pub signed_commits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PullRequestRule {
    pub approvals: u64,
    pub dismiss_stale_approvals: bool,
    pub code_owners: bool,
    pub last_push_approval: bool,
    pub resolved_threads: bool,
    pub merge_methods: Vec<String>,
}

impl Default for PullRequestRule {
    fn default() -> Self {
        Self {
            approvals: 0,
            dismiss_stale_approvals: false,
            code_owners: false,
            last_push_approval: false,
            resolved_threads: false,
            merge_methods: ["merge", "squash", "rebase"].map(String::from).into(),
        }
    }
}

/// What a definition expects of GitHub, or the errors that make it unusable.
pub fn github_settings(text: &str) -> Result<GithubSettings, Vec<Problem>> {
    let problems = validate_toml(DEFINITION_PATH, text, Level::Draft);
    if problems.iter().any(|p| p.severity == Severity::Error) {
        return Err(problems);
    }
    // Valid at the draft level: it parses, and the table has the expected types.
    let Ok(tree) = toml::from_str::<Value>(text) else {
        return Err(problems);
    };
    match tree.get("github") {
        None => Ok(GithubSettings::default()),
        Some(github) => GithubSettings::deserialize(github).map_err(|_| problems),
    }
}

/// The definition with the two reviews reported by the checks `code` and `security`; the rest of the
/// file stays as it is. Refused when the file, or what it would become, is not valid.
pub fn set_reviews(text: &str, code: &str, security: &str) -> Result<String, Vec<Problem>> {
    // First, so that the problems found are the file's own.
    let before = github_settings(text)?;
    if before.reviews.names() == [code, security] {
        return Ok(text.into());
    }
    let cannot = || {
        vec![Problem {
            severity: Severity::Error,
            code: "invalid_toml".into(),
            file: DEFINITION_PATH.into(),
            line: None,
            pointer: "/github".into(),
            message: "the definition cannot be edited".into(),
            hint: "Edit it by hand.".into(),
        }]
    };
    let mut document: DocumentMut = text.parse().map_err(|_| cannot())?;
    let github = document.entry("github").or_insert_with(|| {
        let mut table = Table::new();
        // Its own header would say nothing: `[github.reviews]` is enough.
        table.set_implicit(true);
        Item::Table(table)
    });
    let inline = github.is_inline_table();
    let reviews = github
        .as_table_like_mut()
        .ok_or_else(cannot)?
        .entry("reviews")
        .or_insert_with(|| {
            if inline {
                return Item::Value(InlineTable::new().into());
            }
            let mut table = Table::new();
            table.decor_mut().set_prefix("\n");
            Item::Table(table)
        });
    set(&mut reviews["code"], code);
    set(&mut reviews["security"], security);
    let changed = document.to_string();
    github_settings(&changed)?;
    Ok(changed)
}

/// What the schema cannot say in words that help. The tree may be schema-invalid: an entry with a
/// wrong type is skipped, the schema reports it.
pub(super) fn check(tree: &Value, report: &mut Report<'_>) {
    let mut names = BTreeSet::new();
    let reviews = ReviewChecks::deserialize(&tree["github"]["reviews"]);
    if reviews.is_ok_and(|both| both.code == both.security) {
        report.error(
            &["github".into(), "reviews".into()],
            "github_reviews_same",
            "the review of the pull request and the security review are the same check",
            "name two checks: the security review is a separate one",
        );
    }
    let rules = tree["github"]["rules"].as_array();
    let required = |rule: &Value| rule["reviews"] == true;
    if rules.is_some_and(|all| !all.is_empty() && !all.iter().any(required)) {
        report.error(
            &["github".into(), "rules".into()],
            "github_reviews_missing",
            "no ruleset requires the review of the pull request and the security review",
            "add reviews = true to the ruleset of the branches that receive pull requests",
        );
    }
    for (index, rule) in rules.into_iter().flatten().enumerate() {
        let at = |field: &str| {
            let mut path = vec!["github".into(), "rules".into(), index.to_string()];
            path.extend((!field.is_empty()).then(|| field.to_string()));
            path
        };
        let Ok(read) = GithubRule::deserialize(rule) else {
            continue;
        };
        if !read.name.is_empty() && !names.insert(read.name.clone()) {
            report.error(
                &at("name"),
                "github_rule_duplicate",
                "another entry has the same name",
                "give each ruleset its own name: Spillway finds it on GitHub by name",
            );
        }
        if rule.get("branches").is_some() == rule.get("tags").is_some() {
            report.error(
                &at(""),
                "github_rule_target",
                "a ruleset covers either branches or tags",
                "write `branches` or `tags`, one of the two",
            );
        }
        for field in ["branches", "tags", "except"] {
            let patterns = rule[field].as_array().into_iter().flatten();
            for (item, pattern) in patterns.enumerate() {
                if pattern.as_str().is_some_and(|p| p.starts_with("refs/")) {
                    let mut path = at(field);
                    path.push(item.to_string());
                    report.error(
                        &path,
                        "github_rule_pattern",
                        "the name starts with refs/, which would match nothing",
                        "write the branch or tag name alone, e.g. main",
                    );
                }
            }
        }
        for (field, there, fits, only) in [
            (
                "pull_request",
                read.pull_request.is_some(),
                read.tags.is_empty(),
                "branches",
            ),
            ("reviews", read.reviews, read.tags.is_empty(), "branches"),
        ] {
            if there && !fits {
                report.error(
                    &at(field),
                    "github_rule_field_unused",
                    &format!("this field only goes with `{only}`"),
                    "remove it",
                );
            }
        }
        let merges = read.pull_request.iter().flat_map(|p| &p.merge_methods);
        if read.linear_history
            && read.pull_request.is_some()
            && merges.clone().all(|method| method == "merge")
        {
            report.error(
                &at("linear_history"),
                "github_rule_conflict",
                "nothing could be merged: only merge commits are accepted, and they are forbidden",
                "add squash or rebase to pull_request.merge_methods, or remove linear_history",
            );
        }
        let requires_something = read.pull_request.is_some()
            || read.reviews
            || read.block_creation
            || read.block_update
            || read.block_deletion
            || read.block_force_push
            || read.linear_history
            || read.signed_commits;
        if !requires_something {
            report.error(
                &at(""),
                "github_rule_empty",
                "this ruleset requires nothing",
                "add what it requires, e.g. block_deletion = true, or remove the entry",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";

    fn settings(github: &str) -> Result<GithubSettings, Vec<String>> {
        github_settings(&format!("{HEAD}{github}"))
            .map_err(|all| all.into_iter().map(|p| p.code).collect())
    }

    const REVIEWED: &str =
        "[[github.rules]]\nname = \"Reviews\"\nbranches = [\"main\"]\nreviews = true\n";

    /// One ruleset besides the reviews, `body` being its fields besides the name.
    fn one(body: &str) -> Result<GithubSettings, Vec<String>> {
        settings(&format!(
            "{REVIEWED}[[github.rules]]\nname = \"A\"\n{body}\n"
        ))
    }

    #[test]
    fn a_definition_without_the_table_expects_nothing() {
        assert_eq!(settings(""), Ok(GithubSettings::default()));
    }

    #[test]
    fn a_full_table_is_read_and_what_is_omitted_is_off() {
        let read = settings(
            "[github]\ndefault_branch = \"develop\"\n\
             [[github.rules]]\nname = \"Review\"\nbranches = [\"main\", \"release/*\"]\n\
             except = [\"release/old\"]\npull_request = { approvals = 1 }\n\
             reviews = true\n\
             [[github.rules]]\nname = \"Tags\"\ntags = [\"v*\"]\nblock_deletion = true\n",
        )
        .unwrap();
        assert_eq!(read.default_branch.as_deref(), Some("develop"));
        let [review, tags] = &read.rules[..] else {
            panic!("{read:?}")
        };
        assert_eq!(review.branches, ["main", "release/*"]);
        assert_eq!(review.except, ["release/old"]);
        assert!(review.reviews && !review.block_deletion);
        let pull = review.pull_request.as_ref().unwrap();
        assert_eq!(pull.approvals, 1);
        assert!(!pull.code_owners);
        assert_eq!(pull.merge_methods, ["merge", "squash", "rebase"]);
        assert!(tags.block_deletion && !tags.block_force_push);
        assert_eq!(tags.pull_request, None);
    }

    #[test]
    fn a_ruleset_that_could_not_work_is_refused() {
        for (body, code) in [
            ("block_deletion = true", "github_rule_target"),
            (
                "branches = [\"main\"]\ntags = [\"v*\"]\nblock_deletion = true",
                "github_rule_target",
            ),
            ("branches = [\"main\"]", "github_rule_empty"),
            (
                "branches = [\"main\"]\nblock_deletion = false",
                "github_rule_empty",
            ),
            (
                "branches = [\"refs/heads/main\"]\nblock_deletion = true",
                "github_rule_pattern",
            ),
            (
                "tags = [\"v*\"]\npull_request = {}",
                "github_rule_field_unused",
            ),
            (
                "tags = [\"v*\"]\nblock_deletion = true\nreviews = true",
                "github_rule_field_unused",
            ),
            (
                "branches = [\"main\"]\nchecks = [\"build\"]\nblock_deletion = true",
                "schema_violation",
            ),
            (
                "branches = [\"main\"]\nlinear_history = true\n\
                 pull_request = { merge_methods = [\"merge\"] }",
                "github_rule_conflict",
            ),
            ("branches = []\nblock_deletion = true", "schema_violation"),
            (
                "branches = [\"~OTHER\"]\nblock_deletion = true",
                "schema_violation",
            ),
            (
                "branches = [\"a b\"]\nblock_deletion = true",
                "schema_violation",
            ),
            (
                "branches = [\"main\"]\npull_request = { approvals = 11 }",
                "schema_violation",
            ),
            (
                "branches = [\"main\"]\nblock_deletion = true\nbypass = [\"me\"]",
                "schema_violation",
            ),
        ] {
            assert_eq!(one(body), Err(vec![code.to_string()]), "{body}");
        }
        let twice =
            "[[github.rules]]\nname = \"A\"\nbranches = [\"main\"]\nblock_deletion = true\n";
        assert_eq!(
            settings(&format!("{REVIEWED}{}", twice.repeat(2))),
            Err(vec!["github_rule_duplicate".to_string()])
        );
    }

    #[test]
    fn a_project_that_expects_rulesets_requires_both_reviews() {
        assert!(settings(REVIEWED).unwrap().rules[0].reviews);
        for without in ["", "reviews = false\n"] {
            let rule = format!(
                "[[github.rules]]\nname = \"A\"\nbranches = [\"main\"]\nblock_deletion = true\n{without}"
            );
            assert_eq!(
                settings(&rule),
                Err(vec!["github_reviews_missing".to_string()])
            );
        }
        // The default branch alone, or an empty list, expects no ruleset.
        for none in ["default_branch = \"main\"", "rules = []"] {
            assert!(settings(&format!("[github]\n{none}\n")).is_ok());
        }
    }

    #[test]
    fn the_checks_of_the_two_reviews_are_named_by_the_project() {
        let names = |text: &str| settings(text).map(|read| read.reviews);
        let read = names("[github.reviews]\ncode = \"AI review\"\nsecurity = \"ci / audit\"\n");
        assert_eq!(read.unwrap().names(), ["AI review", "ci / audit"]);
        // One name alone keeps the other's default.
        let read = names("[github.reviews]\nsecurity = \"audit\"\n");
        assert_eq!(read.unwrap().names(), ["spillway/review-code", "audit"]);
        for same in [
            "code = \"a\"\nsecurity = \"a\"",
            "code = \"spillway/review-security\"",
        ] {
            assert_eq!(
                names(&format!("[github.reviews]\n{same}\n")),
                Err(vec!["github_reviews_same".to_string()])
            );
        }
        for bad in ["code = \"\"", "code = \"a\\nb\"", "tests = \"unit\""] {
            assert_eq!(
                names(&format!("[github.reviews]\n{bad}\n")),
                Err(vec!["schema_violation".to_string()]),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_default_branch_is_one_branch() {
        for (name, accepted) in [
            ("main", true),
            ("équipe/principale", true),
            ("-x", false),
            ("release/*", false),
            ("a b", false),
            ("~ALL", false),
        ] {
            let read = settings(&format!("[github]\ndefault_branch = \"{name}\"\n"));
            assert_eq!(read.is_ok(), accepted, "{name}");
        }
    }

    #[test]
    fn the_special_names_of_github_are_accepted() {
        for name in ["~DEFAULT_BRANCH", "~ALL", "v[0-9]*", "équipe/**/*"] {
            let body = format!("branches = [\"{name}\"]\nblock_deletion = true");
            assert!(one(&body).is_ok(), "{name}");
        }
    }

    #[test]
    fn the_two_reviews_change_and_the_rest_stays() {
        let names = |text: &str| {
            let found = github_settings(text).unwrap().reviews;
            [found.code, found.security]
        };
        for before in [
            HEAD.to_string(),
            format!("{HEAD}\n[github]\ndefault_branch = \"main\" # kept\n\n{REVIEWED}"),
            format!("{HEAD}\n{REVIEWED}"),
            format!("{HEAD}\n[github.reviews]\ncode = \"Old\" # why\n"),
            format!("github = {{ default_branch = \"main\" }}\n{HEAD}"),
            format!("github.reviews.code = \"Old\"\n{HEAD}"),
        ] {
            let after = set_reviews(&before, "Code review", "ci / \"security\"").unwrap();
            assert_eq!(
                names(&after),
                ["Code review", "ci / \"security\""],
                "{after}"
            );
            for line in before.lines().filter(|l| l.ends_with("# kept")) {
                assert!(after.contains(line), "{after}");
            }
            assert_eq!(before.contains("# why"), after.contains("# why"));
            let rules = |text: &str| github_settings(text).unwrap().rules;
            assert_eq!(rules(&before), rules(&after));
            // Once more: nothing to change.
            let again = set_reviews(&after, "Code review", "ci / \"security\"").unwrap();
            assert_eq!(again, after);
        }
        let added = set_reviews(HEAD, "a", "b").unwrap();
        let table = "\n[github.reviews]\ncode = \"a\"\nsecurity = \"b\"\n";
        assert_eq!(added, format!("{HEAD}{table}"));
    }

    #[test]
    fn two_reviews_that_would_not_be_valid_are_refused() {
        for (text, code, security) in [
            (HEAD, "same", "same"),
            (HEAD, "", "b"),
            (HEAD, "a\n", "b"),
            ("not toml [", "a", "b"),
            ("schema_version = 1\n", "a", "b"),
        ] {
            assert!(set_reviews(text, code, security).is_err(), "{text} {code}");
        }
    }
}
