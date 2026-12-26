//! The format of `routing.toml` and every refusal of `routing check`.

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;

use crate::Problem;

/// The version of the file format this code reads.
const FORMAT: u32 = 1;

/// The agent roles of the spec (operator's list).
pub const AGENT_ROLES: [&str; 12] = [
    "project-lead",
    "lead-architect",
    "dev-back",
    "dev-front",
    "qa-back",
    "qa-front",
    "fixer",
    "review-code",
    "review-pr",
    "review-security",
    "review-accessibility",
    "review-release",
];

/// Roles at level 5 by default unless the file says otherwise (decision of 2026-12-22).
const DEFAULT_LEVEL_5_ROLES: [&str; 2] = ["project-lead", "review-release"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    // The order of the variants is the order of the pick inside a level.
    Free,
    Subscription,
}

impl Access {
    pub fn word(self) -> &'static str {
        match self {
            Access::Free => "free",
            Access::Subscription => "subscription",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lane {
    #[default]
    Agent,
    Single,
}

impl Lane {
    pub fn word(self) -> &'static str {
        match self {
            Lane::Agent => "agent",
            Lane::Single => "single",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub number: u32,
    pub meaning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub provider: String,
    pub access: Access,
    pub level: u32,
    #[serde(default)]
    pub lane: Lane,
    /// Using it needs the operator's approval.
    #[serde(default)]
    pub validation: bool,
    /// It may receive private code. Off unless written.
    #[serde(default)]
    pub private_code: bool,
}

/// Thresholds of the pick and of the weekly review.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Parameters {
    pub max_failures: i64,
    pub min_success: f64,
    pub min_attempts: i64,
    pub swap_margin: f64,
    pub max_unavailable: f64,
    pub max_wait_hours: i64,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            max_failures: 2,
            min_success: 0.5,
            min_attempts: 10,
            swap_margin: 0.15,
            max_unavailable: 0.5,
            max_wait_hours: 24,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flags {
    default_level_5: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    #[serde(default)]
    default_level_5: bool,
    /// Private unless the file says `private = false`.
    #[serde(default = "yes")]
    private: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    format: u32,
    #[serde(default)]
    parameters: Parameters,
    #[serde(default)]
    levels: Vec<Level>,
    #[serde(default)]
    models: Vec<Model>,
    #[serde(default)]
    projects: BTreeMap<String, Project>,
    #[serde(default)]
    agents: BTreeMap<String, Flags>,
}

/// A matrix that passed every check.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix {
    pub parameters: Parameters,
    /// Sorted by number, from 1 without a gap.
    pub levels: Vec<Level>,
    /// In the order of the file.
    models: Vec<Model>,
    projects: BTreeMap<String, bool>,
    /// The projects declared `private = false`.
    public: HashSet<String>,
    agents: BTreeMap<String, bool>,
}

impl Matrix {
    /// Parse and check `text`. A syntax or type error stops at the first one; a well-formed
    /// file reports every refusal.
    pub fn parse(text: &str) -> Result<Self, Vec<Problem>> {
        let raw: Raw = toml::from_str(text).map_err(|e| {
            // Not the `Display` form: it copies the source line, which could hold a key
            // pasted there by mistake.
            let mut problem = Problem::new(e.message());
            problem.line = e
                .span()
                .and_then(|s| text.as_bytes().get(..s.start))
                .map(|head| head.iter().filter(|&&b| b == b'\n').count() + 1);
            vec![problem]
        })?;
        let problems = refusals(&raw);
        if !problems.is_empty() {
            return Err(problems);
        }
        let flags = |map: BTreeMap<String, Flags>| {
            map.into_iter()
                .map(|(k, v)| (k, v.default_level_5))
                .collect::<BTreeMap<_, _>>()
        };
        let mut levels = raw.levels;
        levels.sort_by_key(|l| l.number);
        let mut agents: BTreeMap<String, bool> = DEFAULT_LEVEL_5_ROLES
            .iter()
            .map(|r| (r.to_string(), true))
            .collect();
        agents.extend(flags(raw.agents));
        let public = raw
            .projects
            .iter()
            .filter(|(_, p)| !p.private)
            .map(|(name, _)| name.clone())
            .collect();
        let projects = raw
            .projects
            .into_iter()
            .map(|(name, p)| (name, p.default_level_5))
            .collect();
        Ok(Self {
            parameters: raw.parameters,
            levels,
            models: raw.models,
            projects,
            public,
            agents,
        })
    }

    /// The level that needs validation: the highest one declared.
    pub fn top_level(&self) -> u32 {
        self.levels.last().map_or(0, |l| l.number)
    }

    /// The models of one level and lane, in the order of the pick: free first, then
    /// subscription, and inside each kind the order of the file.
    pub fn models_at(&self, level: u32, lane: Lane) -> Vec<&Model> {
        let mut found: Vec<&Model> = self
            .models
            .iter()
            .filter(|m| m.level == level && m.lane == lane)
            .collect();
        // Stable sort: the order of the file is kept inside a kind of access.
        found.sort_by_key(|m| m.access);
        found
    }

    pub fn model_count(&self) -> usize {
        self.models.len()
    }

    pub fn project_is_level_5_by_default(&self, project: &str) -> bool {
        self.projects.get(project).copied().unwrap_or(false)
    }

    pub fn agent_is_level_5_by_default(&self, role: &str) -> bool {
        self.agents.get(role).copied().unwrap_or(false)
    }

    /// A project is private unless the file declares `private = false` for it.
    pub fn project_is_private(&self, project: &str) -> bool {
        !self.public.contains(project)
    }

    /// Projects declared `private = false`, by name.
    pub fn public_projects(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.public.iter().map(String::as_str).collect();
        names.sort_unstable();
        names
    }

    /// Projects at level 5 by default, by name.
    pub fn level_5_projects(&self) -> Vec<&str> {
        enabled(&self.projects)
    }

    /// Agent roles at level 5 by default, by name.
    pub fn level_5_agents(&self) -> Vec<&str> {
        enabled(&self.agents)
    }
}

fn enabled(map: &BTreeMap<String, bool>) -> Vec<&str> {
    map.iter()
        .filter(|(_, on)| **on)
        .map(|(name, _)| name.as_str())
        .collect()
}

/// Identifiers are printed, compared and later passed on a command line: no space, no
/// leading dash, a bounded length.
fn is_identifier(s: &str) -> bool {
    is_name(s, "._:/-")
}

/// The identifier of a project, as `[projects.<id>]` writes it: no `/`.
pub fn is_project_id(s: &str) -> bool {
    is_identifier(s) && !s.contains('/')
}

/// As an identifier, plus `@`: the journal names a model `provider/model@version`.
fn is_model_id(s: &str) -> bool {
    is_name(s, "._:/-@")
}

fn is_name(s: &str, extra: &str) -> bool {
    s.len() <= 128
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

/// A refused value, quoted and cut short.
fn quoted(s: &str) -> String {
    let head: String = s.chars().take(40).collect();
    let more = if head.len() < s.len() { "..." } else { "" };
    format!("'{head}{more}'")
}

fn refusals(raw: &Raw) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut refuse = |message: String| problems.push(Problem::new(message));

    if raw.format != FORMAT {
        refuse(format!(
            "format {} is not supported: this version reads format {FORMAT}.",
            raw.format
        ));
    }

    let p = &raw.parameters;
    let ratio = |v: f64| v > 0.0 && v <= 1.0;
    for (ok, name, range) in [
        (
            (1..=10).contains(&p.max_failures),
            "max_failures",
            "1 to 10",
        ),
        (ratio(p.min_success), "min_success", "above 0, up to 1"),
        (
            (1..=10_000).contains(&p.min_attempts),
            "min_attempts",
            "1 to 10000",
        ),
        (
            (0.0..=1.0).contains(&p.swap_margin),
            "swap_margin",
            "0 to 1",
        ),
        (
            ratio(p.max_unavailable),
            "max_unavailable",
            "above 0, up to 1",
        ),
        (
            (1..=720).contains(&p.max_wait_hours),
            "max_wait_hours",
            "1 to 720",
        ),
    ] {
        if !ok {
            refuse(format!("parameter {name} is out of range ({range})."));
        }
    }

    if raw.levels.is_empty() {
        refuse("no level is declared.".into());
    }
    let mut numbers: Vec<u32> = raw.levels.iter().map(|l| l.number).collect();
    numbers.sort_unstable();
    if !numbers.iter().copied().eq(1..=numbers.len() as u32) {
        refuse("level numbers must start at 1, without a gap or a repeat.".into());
    }
    for level in &raw.levels {
        if level.meaning.trim().is_empty() || level.meaning.chars().count() > 200 {
            refuse(format!(
                "level {}: meaning must have 1 to 200 characters.",
                level.number
            ));
        }
    }
    let top = numbers.last().copied().unwrap_or(0);

    let mut seen = HashSet::new();
    for model in &raw.models {
        let name = quoted(&model.id);
        for (ok, what, extra) in [
            (is_model_id(&model.id), "identifier", ". _ : / - @"),
            (is_identifier(&model.provider), "provider", ". _ : / -"),
        ] {
            if !ok {
                refuse(format!(
                    "model {name}: {what} must be 1 to 128 letters, digits or {extra}, starting with a letter or digit."
                ));
            }
        }
        if !numbers.contains(&model.level) {
            refuse(format!("model {name}: unknown level {}.", model.level));
        } else if model.level == top && !model.validation {
            refuse(format!(
                "model {name}: level {top} is the top level, its models need 'validation = true'."
            ));
        } else if model.level != top && model.validation {
            refuse(format!(
                "model {name}: 'validation = true' is only for the top level ({top})."
            ));
        }
        if !seen.insert((model.id.as_str(), model.lane)) {
            refuse(format!(
                "model {name} is listed twice in the {} lane.",
                model.lane.word()
            ));
        }
    }
    for number in &numbers {
        if !raw
            .models
            .iter()
            .any(|m| m.level == *number && m.lane == Lane::Agent)
        {
            refuse(format!(
                "level {number} is empty: no model in the agent lane."
            ));
        }
    }

    for project in raw.projects.keys() {
        if !is_project_id(project) {
            refuse(format!("project {}: invalid identifier.", quoted(project)));
        }
    }
    for role in raw.agents.keys() {
        if !AGENT_ROLES.contains(&role.as_str()) {
            refuse(format!(
                "unknown agent role {}: the roles are {}.",
                quoted(role),
                AGENT_ROLES.join(", ")
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../examples/routing.toml");

    /// Two levels, enough for each refusal.
    const SMALL: &str = r#"
format = 1
[[levels]]
number = 1
meaning = "low"
[[levels]]
number = 2
meaning = "high"
[[models]]
id = "model-a"
provider = "provider-a"
access = "free"
level = 1
[[models]]
id = "model-b"
provider = "provider-b"
access = "subscription"
level = 2
validation = true
"#;

    fn refused(text: &str, expected: &str) {
        let problems = Matrix::parse(text).expect_err(expected);
        assert!(
            problems.iter().any(|p| p.message.contains(expected)),
            "{expected:?} not in {problems:?}"
        );
    }

    fn changed(from: &str, to: &str) -> String {
        assert!(SMALL.contains(from), "{from}");
        SMALL.replacen(from, to, 1)
    }

    fn with(extra: &str) -> String {
        format!("{SMALL}{extra}")
    }

    #[test]
    fn the_example_and_the_small_matrix_are_accepted() {
        assert_eq!(Matrix::parse(EXAMPLE).unwrap().top_level(), 5);
        let m = Matrix::parse(SMALL).unwrap();
        assert_eq!(m.parameters, Parameters::default());
        assert!(!m.models_at(1, Lane::Agent)[0].private_code);
    }

    #[test]
    fn free_comes_first_then_the_order_of_the_file() {
        let model = |id: &str, access: &str| {
            format!(
                "[[models]]\nid = \"{id}\"\nprovider = \"p\"\naccess = \"{access}\"\nlevel = 1\n"
            )
        };
        let text = with(
            &[
                model("sub-1", "subscription"),
                model("free-2", "free"),
                model("sub-2", "subscription"),
                model("free-3", "free"),
            ]
            .concat(),
        );
        let m = Matrix::parse(&text).unwrap();
        let ids: Vec<&str> = m
            .models_at(1, Lane::Agent)
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(ids, ["model-a", "free-2", "free-3", "sub-1", "sub-2"]);
        assert!(m.models_at(1, Lane::Single).is_empty());
    }

    #[test]
    fn unknown_level() {
        refused(&changed("level = 1", "level = 7"), "unknown level 7");
    }

    #[test]
    fn validation_flag_is_required_at_the_top_and_refused_below() {
        refused(
            &changed("validation = true", ""),
            "need 'validation = true'",
        );
        refused(
            &changed("level = 1", "level = 1\nvalidation = true"),
            "only for the top level",
        );
    }

    #[test]
    fn a_model_twice_in_a_lane_but_once_per_lane_is_fine() {
        let again =
            "[[models]]\nid = \"model-a\"\nprovider = \"p\"\naccess = \"free\"\nlevel = 1\n";
        refused(&with(again), "listed twice in the agent lane");
        assert!(Matrix::parse(&with(&format!("{again}lane = \"single\"\n"))).is_ok());
    }

    #[test]
    fn empty_level() {
        refused(
            &changed("level = 1", "level = 1\nlane = \"single\""),
            "level 1 is empty",
        );
    }

    #[test]
    fn levels_are_numbered_from_1_without_gap_or_repeat() {
        for number in ["3", "1", "0"] {
            refused(
                &changed("number = 2", &format!("number = {number}")),
                "without a gap",
            );
        }
        refused("format = 1", "no level");
        refused(&changed("\"low\"", "\"\""), "meaning");
    }

    #[test]
    fn parameters_in_and_out_of_range() {
        let set = |line: &str| with(&format!("[parameters]\n{line}\n"));
        for (name, good, bad) in [
            ("max_failures", ["1", "10"], ["0", "11"]),
            ("min_success", ["0.01", "1.0"], ["0.0", "1.01"]),
            ("min_attempts", ["1", "10000"], ["0", "10001"]),
            ("swap_margin", ["0.0", "1.0"], ["-0.01", "nan"]),
            ("max_unavailable", ["0.01", "1.0"], ["0.0", "inf"]),
            ("max_wait_hours", ["1", "720"], ["-1", "721"]),
        ] {
            for v in good {
                assert!(
                    Matrix::parse(&set(&format!("{name} = {v}"))).is_ok(),
                    "{name} {v}"
                );
            }
            for v in bad {
                refused(&set(&format!("{name} = {v}")), name);
            }
        }
    }

    #[test]
    fn unknown_keys_values_and_formats_are_refused() {
        refused(&changed("format = 1", "format = 2"), "format 2");
        refused(&changed("format = 1", ""), "missing field `format`");
        refused(&changed("\"free\"", "\"paid\""), "unknown variant");
        refused(&with("api_key = \"x\"\n"), "unknown field");
        refused(&with("[parameters]\nmax_failure = 1\n"), "unknown field");
    }

    #[test]
    fn a_parse_error_gives_the_line_and_never_copies_it() {
        let problems = Matrix::parse(&with("api_key = \"secret-value\"\n")).unwrap_err();
        assert_eq!(problems[0].line, Some(SMALL.lines().count() + 1));
        assert!(
            !problems[0].message.contains("secret-value"),
            "{problems:?}"
        );
    }

    #[test]
    fn identifiers_are_validated_and_escaped() {
        for bad in ["", "-x", "a b", "a\\n", "a\\u001b", &"a".repeat(129)] {
            refused(&changed("\"model-a\"", &format!("\"{bad}\"")), "identifier");
            refused(
                &changed("\"provider-a\"", &format!("\"{bad}\"")),
                "provider",
            );
        }
        let problems = Matrix::parse(&changed("\"model-a\"", "\"a\\u001b\"")).unwrap_err();
        assert!(problems.iter().all(|p| !p.message.contains('\u{1b}')));
        refused(
            &with("[projects.\"a/b\"]\ndefault_level_5 = true\n"),
            "project",
        );
    }

    #[test]
    fn a_model_identifier_may_carry_a_version_as_the_journal_writes_it() {
        assert!(Matrix::parse(&changed("\"model-a\"", "\"provider-a/model-a@1\"")).is_ok());
        refused(&changed("\"provider-a\"", "\"a@1\""), "provider");
    }

    #[test]
    fn level_5_by_default_for_projects_and_roles() {
        let m = Matrix::parse(SMALL).unwrap();
        assert_eq!(m.level_5_agents(), ["project-lead", "review-release"]);
        assert!(m.level_5_projects().is_empty());

        let m = Matrix::parse(&with(
            "[projects.alpha]\ndefault_level_5 = true\n[projects.beta]\ndefault_level_5 = false\n\
             [agents.project-lead]\ndefault_level_5 = false\n[agents.fixer]\ndefault_level_5 = true\n",
        ))
        .unwrap();
        assert!(m.project_is_level_5_by_default("alpha"));
        assert!(!m.project_is_level_5_by_default("beta"));
        assert!(!m.project_is_level_5_by_default("gamma"));
        assert!(!m.agent_is_level_5_by_default("project-lead"));
        assert_eq!(m.level_5_agents(), ["fixer", "review-release"]);

        refused(
            &with("[agents.lead]\ndefault_level_5 = true\n"),
            "unknown agent role",
        );
    }

    #[test]
    fn several_refusals_are_reported_together() {
        let text = changed("level = 1", "level = 7") + "[parameters]\nmax_failures = 0\n";
        // Unknown level, the level left empty, and the parameter.
        assert_eq!(Matrix::parse(&text).unwrap_err().len(), 3);
    }
}
