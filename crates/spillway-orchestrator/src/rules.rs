//! What the orchestrator keeps of the reaction rules of a project (`specs/spec-rules.md`), and
//! the commands that show and enable them.
//!
//! The rules come from the project's base branch, which never says what is enabled: see
//! [`crate::activation`].

use std::collections::BTreeMap;

use jiff::civil::{Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway_project::definition::{Action, Day, Rule, Trigger};

use crate::activation::Times;
use crate::error::Failure;
use crate::store::{Projects, Store};

/// Passes `rule.runs` gives when no rule is named.
const MAX_ALL_RUNS: usize = 500;
/// Finished passes kept for each rule.
const KEPT_PASSES: usize = 50;
/// Times looked for before saying that a schedule has none.
const MAX_DAYS: usize = 40;

/// The state file of one project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectRules {
    /// When the rules were last read.
    pub checked_at: Option<String>,
    /// Why they could not be read since.
    pub error: Option<String>,
    /// Problems of the file, in words; with an error among them there is no rule.
    pub problems: Vec<String>,
    pub base: Option<String>,
    pub rules: Vec<Known>,
    pub places: Vec<Place>,
    /// Rule, then environment, then since when it is enabled there.
    pub enabled: Times,
    /// The same for what was turned off from this account, where the operator's enables.
    pub turned_off: Times,
    /// Why what the operator enabled cannot be told: nothing is.
    #[serde(skip)]
    pub switches_error: Option<String>,
    /// What the forge had at the last look; `None`: the next look starts from what it finds.
    pub heads: Option<Heads>,
    /// The schedules are handled up to this time.
    pub looked_at: Option<String>,
    pub next_look: Option<String>,
    pub passes: Vec<Pass>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    #[serde(flatten)]
    pub rule: Rule,
    /// Whether the project has the agent active; `None` for a run.
    pub agent_active: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heads {
    pub branches: BTreeMap<String, String>,
    /// The highest pull request number seen.
    pub pull_request: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Where agents work.
    Dev,
    /// Where runs run.
    Runner,
}

/// An environment where rules can be enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub role: Role,
    /// The `dev` environment the orchestrator asks: itself, or one that uses this runner.
    pub via: String,
    /// The project as `via` names it, once it is known to have it.
    pub repository: Option<String>,
    /// Why nothing can start there: `unreachable`, `not_cloned`, `ambiguous` or `incompatible`.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Event {
    Push {
        branch: String,
        /// `None`: the branch is new.
        before: Option<String>,
    },
    PullRequest {
        number: u64,
    },
    Schedule {
        at: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ended {
    Done,
    Failed,
    Skipped,
}

/// One time a rule was started, or should have been.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    pub id: String,
    pub rule: String,
    pub environment: String,
    pub event: Event,
    /// The commit it is about.
    pub commit: Option<String>,
    pub at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// `None` until it has ended.
    pub result: Option<Ended>,
    /// A stable word for how it ended, and the same for people.
    pub reason: Option<String>,
    pub note: Option<String>,
    /// The task of an agent.
    pub task: Option<String>,
    /// Where the run was asked, for a run.
    pub via: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before: Option<String>,
}

impl Pass {
    pub fn end(&mut self, now: Timestamp, result: Ended, reason: &str, note: impl Into<String>) {
        self.finished_at = Some(now.to_string());
        self.result = Some(result);
        self.reason = Some(reason.into());
        self.note = Some(note.into()).filter(|n| !n.is_empty());
        self.not_before = None;
    }

    fn state(&self) -> PassState {
        match (&self.result, &self.started_at) {
            (Some(_), _) => PassState::Ended,
            (None, Some(_)) => PassState::Running,
            (None, None) => PassState::Queued,
        }
    }

    fn duration(&self) -> Option<i64> {
        let time = |text: &Option<String>| text.as_ref()?.parse::<Timestamp>().ok();
        let took = time(&self.finished_at)?.duration_since(time(&self.started_at)?);
        Some(took.as_secs().max(0))
    }

    fn shown(&self) -> ShownPass {
        ShownPass {
            id: self.id.clone(),
            environment: self.environment.clone(),
            event: self.event.clone(),
            commit: self.commit.clone(),
            at: self.at.clone(),
            started_at: self.started_at.clone(),
            finished_at: self.finished_at.clone(),
            state: self.state(),
            result: self.result,
            duration_seconds: self.duration(),
            reason: self.reason.clone(),
            note: self.note.clone(),
            task: self.task.clone(),
        }
    }
}

/// What `rule.list` says of one project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub project: String,
    pub checked_at: Option<String>,
    pub error: Option<String>,
    pub problems: Vec<String>,
    /// Why no rule can be enabled there; absent from older orchestrators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switches_error: Option<String>,
    pub rules: Vec<ShownRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownRule {
    pub project: String,
    #[serde(flatten)]
    pub rule: Rule,
    pub scheduled: bool,
    pub next_at: Option<String>,
    pub role: Role,
    pub agent_active: Option<bool>,
    pub environments: Vec<ShownPlace>,
    pub last_pass: Option<ShownPass>,
    /// How many passes `rule.runs` gives.
    #[serde(default)]
    pub pass_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownPlace {
    pub name: String,
    pub enabled: bool,
    pub since: Option<String>,
    /// Why it cannot be enabled there.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PassState {
    Queued,
    Running,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownPass {
    pub id: String,
    pub environment: String,
    pub event: Event,
    pub commit: Option<String>,
    pub at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub state: PassState,
    pub result: Option<Ended>,
    pub duration_seconds: Option<i64>,
    pub reason: Option<String>,
    pub note: Option<String>,
    pub task: Option<String>,
}

/// A pass among those of other rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassOf {
    pub project: String,
    pub rule: String,
    #[serde(flatten)]
    pub pass: ShownPass,
}

/// The role of the environments a rule can be enabled on: a runner has neither agent nor secret,
/// and a run goes to a runner.
pub fn role_of(rule: &Rule) -> Role {
    match rule.action {
        Action::Agent { .. } => Role::Dev,
        Action::Run { .. } => Role::Runner,
    }
}

impl ProjectRules {
    pub fn is_enabled(&self, rule: &str, environment: &str) -> bool {
        let on = self.enabled.get(rule);
        on.is_some_and(|on| on.contains_key(environment))
    }

    pub fn known(&self, rule: &str) -> Option<&Known> {
        self.rules.iter().find(|k| k.rule.name == rule)
    }

    pub fn place(&self, environment: &str, role: Role) -> Option<&Place> {
        self.places
            .iter()
            .find(|p| p.name == environment && p.role == role)
    }

    /// The known rules that are enabled somewhere they can be, with that place and since when.
    pub fn active(&self) -> impl Iterator<Item = (&Known, &Place, &str)> {
        self.rules.iter().flat_map(move |known| {
            self.enabled
                .get(&known.rule.name)
                .into_iter()
                .flatten()
                .filter_map(move |(name, since)| {
                    let place = self.place(name, role_of(&known.rule))?;
                    Some((known, place, since.as_str()))
                })
        })
    }

    /// Forget the oldest finished passes of each rule. The passes are in the order they came.
    pub fn trim(&mut self) {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut kept: Vec<Pass> = Vec::new();
        for pass in self.passes.drain(..).rev() {
            let count = seen.entry(pass.rule.clone()).or_default();
            if pass.result.is_some() {
                *count += 1;
            }
            if pass.result.is_none() || *count <= KEPT_PASSES {
                kept.push(pass);
            }
        }
        kept.reverse();
        self.passes = kept;
    }

    fn shown(&self, project: &str, known: &Known, now: Timestamp) -> ShownRule {
        let rule = &known.rule;
        let role = role_of(rule);
        let enabled = self.enabled.get(&rule.name);
        let since = |name: &str| enabled.and_then(|e| e.get(name));
        let environments: Vec<_> = self
            .places
            .iter()
            .filter(|p| p.role == role)
            .map(|p| ShownPlace {
                name: p.name.clone(),
                enabled: since(&p.name).is_some(),
                since: since(&p.name).cloned(),
                reason: p.reason.clone(),
            })
            .collect();
        let passes = || self.passes.iter().filter(|p| p.rule == rule.name);
        let next = next_time(&rule.trigger, now).map(|t| t.to_string());
        ShownRule {
            project: project.into(),
            rule: rule.clone(),
            scheduled: matches!(rule.trigger, Trigger::Schedule { .. }),
            next_at: next,
            role,
            agent_active: known.agent_active,
            environments,
            last_pass: passes().next_back().map(Pass::shown),
            pass_count: passes().count(),
        }
    }
}

fn weekday(day: Day) -> Weekday {
    match day {
        Day::Mon => Weekday::Monday,
        Day::Tue => Weekday::Tuesday,
        Day::Wed => Weekday::Wednesday,
        Day::Thu => Weekday::Thursday,
        Day::Fri => Weekday::Friday,
        Day::Sat => Weekday::Saturday,
        Day::Sun => Weekday::Sunday,
    }
}

/// The times of a schedule after `from`, in order, over the next days. Empty for another
/// trigger, or a time zone this machine does not know.
fn times(trigger: &Trigger, from: Timestamp) -> Vec<Timestamp> {
    let Trigger::Schedule { at, days, timezone } = trigger else {
        return Vec::new();
    };
    let (Ok(zone), Ok(time)) = (TimeZone::get(timezone), Time::strptime("%H:%M", at)) else {
        return Vec::new();
    };
    let first = zone.to_datetime(from).date();
    first
        .series(1.day())
        .take(MAX_DAYS)
        .filter(|date| days.is_empty() || days.iter().any(|d| weekday(*d) == date.weekday()))
        // A time the clocks skip is moved after the gap; one they repeat is the first.
        .filter_map(|date| {
            Some(
                date.to_datetime(time)
                    .to_zoned_datetime(zone.clone())
                    .ok()?
                    .timestamp(),
            )
        })
        .filter(|t| *t > from)
        .collect()
}

pub fn next_time(trigger: &Trigger, now: Timestamp) -> Option<Timestamp> {
    times(trigger, now).into_iter().next()
}

/// The times of a schedule in `(from, to]`.
pub fn due(trigger: &Trigger, from: Timestamp, to: Timestamp) -> Vec<Timestamp> {
    let mut found = times(trigger, from);
    found.retain(|t| *t <= to);
    found
}

pub fn unknown_time_zone(trigger: &Trigger) -> bool {
    matches!(trigger, Trigger::Schedule { timezone, .. } if TimeZone::get(timezone).is_err())
}

fn unknown_rule() -> Failure {
    Failure::invalid("the project has no such rule")
}

/// `rule.list`: the rules of one project, or of all.
pub fn list(
    store: &Store,
    projects: &Projects,
    only: Option<&str>,
    now: Timestamp,
) -> Result<Value, Failure> {
    let mut shown = Vec::new();
    for name in projects.keys().filter(|p| only.is_none_or(|o| o == *p)) {
        let state = store.rules(name)?;
        let rules: Vec<_> = state
            .rules
            .iter()
            .map(|known| state.shown(name, known, now))
            .collect();
        shown.push(Listed {
            project: name.clone(),
            checked_at: state.checked_at,
            error: state.error,
            switches_error: state.switches_error,
            problems: state.problems,
            rules,
        });
    }
    let by = if store.switches.by_operator_account() {
        "operator-account"
    } else {
        "declared"
    };
    Ok(json!({ "projects": shown, "enabled_by": by }))
}

/// `rule.runs`: the passes of a rule, the last first.
pub fn runs(store: &Store, project: &str, rule: &str) -> Result<Value, Failure> {
    let state = store.rules(project)?;
    let runs: Vec<_> = state
        .passes
        .iter()
        .rev()
        .filter(|p| p.rule == rule)
        .map(Pass::shown)
        .collect();
    if runs.is_empty() && state.known(rule).is_none() {
        return Err(unknown_rule());
    }
    Ok(json!({"project": project, "rule": rule, "runs": runs}))
}

/// `rule.runs` without a rule: the last passes of every rule of these projects, the last first.
pub fn all_runs<'a>(
    store: &Store,
    projects: impl Iterator<Item = &'a String>,
) -> Result<Value, Failure> {
    let mut runs = Vec::new();
    for project in projects {
        let state = store.rules(project)?;
        runs.extend(state.passes.iter().map(|pass| PassOf {
            project: project.clone(),
            rule: pass.rule.clone(),
            pass: pass.shown(),
        }));
    }
    runs.sort_by(|a, b| b.pass.at.cmp(&a.pass.at));
    runs.truncate(MAX_ALL_RUNS);
    Ok(json!({ "runs": runs }))
}

/// `rule.enable`, once the caller is known to be the operator.
pub fn enable(
    store: &Store,
    project: &str,
    rule: &str,
    environment: &str,
    enabled: bool,
    now: Timestamp,
) -> Result<Value, Failure> {
    let mut state = store.rules(project)?;
    let known = state.known(rule).cloned();
    let by_account = store.switches.by_operator_account();
    if enabled && by_account {
        return Err(Failure::new(
            "not_permitted",
            "on this environment, only the operator account enables a rule: send this request \
             to `spillway-orchestrator rpc` under that account",
        ));
    }
    if enabled {
        let known = known.as_ref().ok_or_else(unknown_rule)?;
        let role = role_of(&known.rule);
        let place = state.place(environment, role).ok_or_else(|| {
            Failure::invalid(match role {
                Role::Dev => {
                    "a rule that starts an agent is enabled on a dev environment of the project: \
                     a runner has neither agent nor secret"
                }
                Role::Runner => {
                    "a rule that starts a run is enabled on a runner that a dev environment of \
                     the project uses"
                }
            })
        })?;
        if let Some(reason) = &place.reason {
            return Err(Failure::new(
                "invalid_state",
                format!("the rule cannot be enabled there: {reason}"),
            ));
        }
        state
            .enabled
            .entry(rule.into())
            .or_default()
            .entry(environment.into())
            .or_insert_with(|| now.to_string());
        state.next_look = None;
    } else {
        // Always possible, for a rule or an environment that is gone too.
        if by_account && (state.is_enabled(rule, environment) || state.switches_error.is_some()) {
            let off = state.turned_off.entry(rule.into()).or_default();
            off.insert(environment.into(), now.to_string());
        }
        if let Some(on) = state.enabled.get_mut(rule) {
            on.remove(environment);
        }
        state.enabled.retain(|_, on| !on.is_empty());
        for pass in &mut state.passes {
            let waits = pass.rule == rule
                && pass.environment == environment
                && pass.started_at.is_none()
                && pass.result.is_none();
            if waits {
                pass.end(now, Ended::Skipped, "disabled", "the rule was turned off");
            }
        }
    }
    store.save_rules(project, &state)?;
    Ok(json!({
        "project": project, "name": rule, "environment": environment, "enabled": enabled,
        "rule": known.map(|known| state.shown(project, &known, now)),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn schedule(time: &str, days: &[Day], timezone: &str) -> Trigger {
        Trigger::Schedule {
            at: time.into(),
            days: days.to_vec(),
            timezone: timezone.into(),
        }
    }

    #[test]
    fn a_schedule_is_in_its_own_time_zone_and_follows_its_clock() {
        // 2026-12-26 is a Saturday.
        let now = at("2026-12-26T01:59:00Z");
        for (trigger, next) in [
            (schedule("03:00", &[], "UTC"), "2026-12-26T03:00:00Z"),
            (
                schedule("03:00", &[], "Europe/Paris"),
                "2026-12-26T02:00:00Z",
            ),
            (
                schedule("02:59", &[], "Europe/Paris"),
                "2026-12-27T01:59:00Z",
            ),
            (
                schedule("03:00", &[Day::Mon], "UTC"),
                "2026-12-28T03:00:00Z",
            ),
        ] {
            assert_eq!(next_time(&trigger, now), Some(at(next)), "{trigger:?}");
        }
        // Summer time: 03:00 in Paris is 01:00 UTC. The night 02:30 does not exist, it is later.
        let paris = |time| schedule(time, &[], "Europe/Paris");
        let night = at("2026-03-28T23:00:00Z");
        assert_eq!(
            next_time(&paris("03:00"), night),
            Some(at("2026-03-29T01:00:00Z"))
        );
        assert_eq!(
            next_time(&paris("02:30"), night),
            Some(at("2026-03-29T01:30:00Z"))
        );
        let nowhere = schedule("03:00", &[], "Mars/Olympus");
        assert_eq!(next_time(&nowhere, now), None);
        assert!(unknown_time_zone(&nowhere) && !unknown_time_zone(&paris("03:00")));
        assert_eq!(next_time(&Trigger::PullRequest, now), None);
    }

    #[test]
    fn what_is_due_is_after_the_last_look_and_not_ahead() {
        let trigger = schedule("03:00", &[], "UTC");
        let due = |from: &str, to: &str| due(&trigger, at(from), at(to)).len();
        assert_eq!(due("2026-12-26T02:59:00Z", "2026-12-26T03:00:00Z"), 1);
        assert_eq!(due("2026-12-26T03:00:00Z", "2026-12-26T03:01:00Z"), 0);
        assert_eq!(due("2026-12-23T04:00:00Z", "2026-12-26T03:01:00Z"), 3);
    }

    #[test]
    fn the_last_passes_of_each_rule_are_kept_and_the_open_ones() {
        let pass = |rule: &str, id: usize, result| Pass {
            id: id.to_string(),
            rule: rule.into(),
            environment: "one".into(),
            event: Event::PullRequest { number: 1 },
            commit: None,
            at: String::new(),
            started_at: None,
            finished_at: None,
            result,
            reason: None,
            note: None,
            task: None,
            via: None,
            not_before: None,
        };
        let mut state = ProjectRules::default();
        state.passes.push(pass("a", 0, None));
        state.passes.push(pass("b", 1, Some(Ended::Done)));
        for id in 2..62 {
            state.passes.push(pass("a", id, Some(Ended::Done)));
        }
        state.trim();
        assert_eq!(state.passes.len(), 2 + KEPT_PASSES);
        assert_eq!(state.passes[0].id, "0");
        assert_eq!(state.passes[1].id, "1");
        assert_eq!(state.passes[2].id, "12");
    }
}
