//! The "Weekly review" of `specs/spec-model-routing.md`: proposals of changes to the matrix,
//! computed from the attempts. No model is called and nothing is written: the operator decides.
//!
//! Where the spec leaves a rule open, the one that proposes less is taken. In particular, an
//! attempt that nobody reviewed and that was not escalated can neither push a model down (it is
//! taken as a success) nor up (it is taken as a failure).

use std::collections::{BTreeMap, BTreeSet};

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use serde_json::{json, Value};
use spillway_routing::{Lane, Matrix};

use crate::event;
use crate::stats::{self, Cell, Filter};
use crate::view::Attempt;

/// The figures cover this long, unless `since` is given.
pub const FIGURES_WEEKS: i64 = 8;
/// "No successful answer" and the waits look at this long.
pub const WEEK_DAYS: i64 = 7;

/// In the order of the spec, which is the order of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    MoveDown,
    MoveUp,
    Reorder,
    Place,
    Retire,
    RaiseLoad,
}

impl Kind {
    pub fn words(self) -> &'static str {
        match self {
            Kind::MoveDown => "move down",
            Kind::MoveUp => "move up",
            Kind::Reorder => "reorder",
            Kind::Place => "place",
            Kind::Retire => "retire",
            Kind::RaiseLoad => "raise load",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Proposal {
    pub kind: Kind,
    /// `None` for a proposal about a whole level.
    pub model: Option<String>,
    /// The level the figures were measured at.
    pub level: u32,
    pub lane: &'static str,
    /// What the operator could edit.
    pub change: String,
    /// Why, with numbers, units and sample sizes.
    pub reason: String,
    pub figures: BTreeMap<&'static str, Value>,
    /// The attempts behind the figures, so that a forged series can be seen.
    pub attempts: Vec<String>,
}

/// Something the operator should know, for which no change is proposed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub model: String,
    pub level: u32,
    pub lane: &'static str,
    pub message: String,
    pub attempts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NotEnough {
    pub model: String,
    pub level: u32,
    pub lane: &'static str,
    /// Finished attempts, without `quota` and `error`; for a model not in the matrix, those
    /// picked by the operator.
    pub attempts: u64,
    pub needed: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub generated_at: String,
    /// The figures cover the attempts started from here.
    pub since: String,
    pub week_since: String,
    pub proposals: Vec<Proposal>,
    pub notes: Vec<Note>,
    pub not_enough_data: Vec<NotEnough>,
    /// Figures per level, lane and model.
    pub models: Vec<Cell>,
    /// Figures per agent, language, level, lane and model.
    pub cells: Vec<Cell>,
}

/// What one model did at one level in one lane.
struct Group<'a> {
    cell: Cell,
    attempts: Vec<&'a Attempt>,
    /// Finished `done`, not escalated, and not reviewed: neither a success nor a failure.
    open: u64,
    /// Among `open`, those the figures count as first pass.
    open_first: u64,
    /// Among `open`, those that report their tokens.
    open_with_tokens: u64,
    /// Attempts that report their tokens.
    with_tokens: u64,
}

impl Group<'_> {
    fn ids(&self) -> Vec<String> {
        self.attempts.iter().map(|a| a.start.id.clone()).collect()
    }

    /// The success rate if every open attempt had been accepted.
    fn best_rate(&self) -> Option<f64> {
        (self.cell.attempts > 0)
            .then(|| (self.cell.successes + self.open) as f64 / self.cell.attempts as f64)
    }
}

fn is_open(a: &Attempt) -> bool {
    a.reviews.is_empty()
        && a.finish
            .as_ref()
            .is_some_and(|f| f.outcome == "done" && !f.escalated)
}

fn tokens_known(a: &Attempt) -> bool {
    a.finish.as_ref().is_some_and(|f| {
        matches!(f.tokens_in, event::Tokens::Count(_))
            && matches!(f.tokens_out, event::Tokens::Count(_))
    })
}

fn counted(a: &Attempt) -> bool {
    a.finish
        .as_ref()
        .is_some_and(|f| !matches!(f.outcome.as_str(), "quota" | "error"))
}

fn group<'a>(attempts: Vec<&'a Attempt>) -> Option<Group<'a>> {
    let cell = stats::by_model(attempts.iter().copied(), &Filter::default()).pop()?;
    let count = |keep: &dyn Fn(&Attempt) -> bool| {
        attempts.iter().filter(|a| counted(a) && keep(a)).count() as u64
    };
    Some(Group {
        open: count(&is_open),
        open_first: count(&|a| is_open(a) && a.finish.as_ref().is_some_and(|f| f.tests_first_pass)),
        open_with_tokens: count(&|a| is_open(a) && tokens_known(a)),
        with_tokens: count(&tokens_known),
        cell,
        attempts,
    })
}

fn successes_with_tokens(g: &Group) -> u64 {
    g.attempts
        .iter()
        .filter(|a| {
            tokens_known(a)
                && a.verdict.as_deref() == Some("accepted")
                && a.finish.as_ref().is_some_and(|f| {
                    !f.escalated && !matches!(f.outcome.as_str(), "quota" | "error")
                })
        })
        .count() as u64
}

type Key<'a> = (u32, &'a str, &'a str);

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let high = *values.get(values.len() / 2)?;
    Some((values[(values.len() - 1) / 2] + high) / 2.0)
}

fn percent(rate: f64) -> String {
    format!("{:.1}%", rate * 100.0)
}

fn instant_of(at: &str) -> Option<Timestamp> {
    event::instant(at).ok()
}

struct Review<'a> {
    matrix: &'a Matrix,
    /// The attempts of the figures, by level, lane and model.
    groups: BTreeMap<Key<'a>, Group<'a>>,
    min: u64,
    report: Report,
}

/// The review of `attempts` as seen at `now`. `since` replaces the start of the figures.
pub fn review(
    matrix: &Matrix,
    attempts: &BTreeMap<String, Attempt>,
    since: Option<Timestamp>,
    now: Timestamp,
) -> Report {
    let since = since.unwrap_or(now - SignedDuration::from_hours(FIGURES_WEEKS * 7 * 24));
    let week = (now - SignedDuration::from_hours(WEEK_DAYS * 24)).max(since);
    let filter = Filter {
        since: Some(since),
        ..Filter::default()
    };
    let kept: Vec<&Attempt> = attempts
        .values()
        .filter(|a| instant_of(&a.start.at).is_some_and(|at| at >= since))
        .collect();
    let mut by_key: BTreeMap<Key, Vec<&Attempt>> = BTreeMap::new();
    for a in &kept {
        let s = &a.start;
        by_key
            .entry((s.level, &s.lane, &s.model))
            .or_default()
            .push(a);
    }
    let mut review = Review {
        matrix,
        groups: by_key
            .into_iter()
            .filter_map(|(key, list)| Some((key, group(list)?)))
            .collect(),
        min: matrix.parameters.min_attempts.max(1) as u64,
        report: Report {
            generated_at: format!("{now:.0}"),
            since: format!("{since:.0}"),
            week_since: format!("{week:.0}"),
            proposals: Vec::new(),
            notes: Vec::new(),
            not_enough_data: Vec::new(),
            models: stats::by_model(kept.iter().copied(), &filter),
            cells: stats::table(kept.iter().copied(), &filter),
        },
    };
    for level in &matrix.levels {
        for lane in [Lane::Agent, Lane::Single] {
            review.level(level.number, lane);
            review.order(level.number, lane);
        }
    }
    review.place();
    review.retire(&kept, week);
    review.waits(attempts, week, now);
    review.emptied();
    let mut report = review.report;
    report.proposals.sort_by(|a, b| {
        (a.kind, a.level, a.lane, &a.model).cmp(&(b.kind, b.level, b.lane, &b.model))
    });
    report
}

impl<'a> Review<'a> {
    /// The models the matrix places at this level and lane, in the order of the pick.
    fn placed(&self, level: u32, lane: Lane) -> Vec<&'a str> {
        let matrix: &'a Matrix = self.matrix;
        matrix
            .models_at(level, lane)
            .iter()
            .map(|m| m.id.as_str())
            .collect()
    }

    /// The groups of the models of this level and lane that have enough attempts.
    fn enough(&self, level: u32, lane: Lane) -> Vec<&Group<'a>> {
        self.placed(level, lane)
            .into_iter()
            .filter_map(|model| self.groups.get(&(level, lane.word(), model)))
            .filter(|g| g.cell.attempts >= self.min)
            .collect()
    }

    /// Move down, move up, or not enough data.
    fn level(&mut self, level: u32, lane: Lane) {
        let top = self.matrix.top_level();
        let floor = self.matrix.parameters.min_success;
        let lane_word = lane.word();
        let level_median = median(
            self.enough(level, lane)
                .iter()
                .filter_map(|g| g.best_rate())
                .collect(),
        );
        let peers = self.enough(level, lane).len();
        let best_above = self
            .enough(level + 1, lane)
            .iter()
            .filter_map(|g| Some((g.cell.first_pass_rate?, g.cell.model.clone())))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        for model in self.placed(level, lane) {
            let group = self.groups.get(&(level, lane_word, model));
            let n = group.map_or(0, |g| g.cell.attempts);
            let Some(g) = group.filter(|_| n >= self.min) else {
                self.report.not_enough_data.push(NotEnough {
                    model: model.into(),
                    level,
                    lane: lane_word,
                    attempts: n,
                    needed: self.min,
                });
                continue;
            };
            let (Some(best), Some(sure)) = (
                stats::wilson(g.cell.successes + g.open, n),
                stats::wilson(g.cell.successes, n),
            ) else {
                continue;
            };
            if best.high < floor {
                let reason = format!(
                    "success {} at most ({} of {n} attempts, {} of them unreviewed and taken as \
                     successes); upper bound of the 95% interval {} is under the floor {}",
                    percent((g.cell.successes + g.open) as f64 / n as f64),
                    g.cell.successes + g.open,
                    g.open,
                    percent(best.high),
                    percent(floor),
                );
                // Never out of the top level: that would drop the approval it needs.
                if level == 1 || level == top {
                    let why = if level == 1 {
                        "there is no lower level"
                    } else {
                        "a model of the top level is never moved under it"
                    };
                    self.report.notes.push(Note {
                        model: model.into(),
                        level,
                        lane: lane_word,
                        message: format!("{reason}; no move proposed: {why}"),
                        attempts: g.ids(),
                    });
                } else {
                    self.report.proposals.push(Proposal {
                        kind: Kind::MoveDown,
                        model: Some(model.into()),
                        level,
                        lane: lane_word,
                        change: format!("move from level {level} to level {}", level - 1),
                        reason,
                        figures: BTreeMap::from([
                            ("attempts", json!(n)),
                            ("successes", json!(g.cell.successes)),
                            ("unreviewed", json!(g.open)),
                            ("interval_high", json!(best.high)),
                            ("min_success", json!(floor)),
                        ]),
                        attempts: g.ids(),
                    });
                }
                continue;
            }
            // Never into the top level. A median of one model says nothing.
            if level + 1 >= top || peers < 2 {
                continue;
            }
            let (Some(median), Some((above, above_model))) = (level_median, &best_above) else {
                continue;
            };
            let first = g.cell.first_passes.saturating_sub(g.open_first);
            let first_rate = first as f64 / n as f64;
            if sure.low > median && first_rate >= *above {
                self.report.proposals.push(Proposal {
                    kind: Kind::MoveUp,
                    model: Some(model.into()),
                    level,
                    lane: lane_word,
                    change: format!("move from level {level} to level {}", level + 1),
                    reason: format!(
                        "lower bound of the 95% interval of success {} is above the median {} of \
                         {peers} models of level {level} ({} of {n} attempts succeeded); first \
                         pass {} ({first} of {n}) is at least the {} of {above_model}, the best \
                         of level {}",
                        percent(sure.low),
                        percent(median),
                        g.cell.successes,
                        percent(first_rate),
                        percent(*above),
                        level + 1,
                    ),
                    figures: BTreeMap::from([
                        ("attempts", json!(n)),
                        ("successes", json!(g.cell.successes)),
                        ("interval_low", json!(sure.low)),
                        ("level_median", json!(median)),
                        ("first_pass_rate", json!(first_rate)),
                        ("best_first_pass_above", json!(above)),
                    ]),
                    attempts: g.ids(),
                });
            }
        }
    }

    /// A model tried after a clearly dearer one of the same level, lane and kind of access.
    fn order(&mut self, level: u32, lane: Lane) {
        let margin = self.matrix.parameters.swap_margin;
        let matrix: &'a Matrix = self.matrix;
        let models = matrix.models_at(level, lane);
        for (position, later) in models.iter().enumerate() {
            let Some(cheap) = self.priced(level, lane, &later.id) else {
                continue;
            };
            // The later model at its dearest: unreviewed attempts are failures.
            let Some(cost) = cheap.cell.tokens_per_success else {
                continue;
            };
            let found = models[..position]
                .iter()
                .filter(|m| m.access == later.access)
                .find_map(|earlier| {
                    let g = self.priced(level, lane, &earlier.id)?;
                    // The earlier one at its cheapest: unreviewed attempts are successes.
                    let sure = successes_with_tokens(g);
                    let dear = g.cell.tokens_per_success? * sure as f64
                        / (sure + g.open_with_tokens) as f64;
                    ((dear - cost) / dear > margin).then_some((earlier, g, dear))
                });
            let Some((earlier, g, dear)) = found else {
                continue;
            };
            let proposal = Proposal {
                kind: Kind::Reorder,
                model: Some(later.id.clone()),
                level,
                lane: lane.word(),
                change: format!("write it before {} in level {level}", earlier.id),
                reason: format!(
                    "{cost:.0} tokens per success ({} attempts with tokens) against {dear:.0} for \
                     {} ({} attempts with tokens): {} cheaper, more than the margin {}",
                    cheap.with_tokens,
                    earlier.id,
                    g.with_tokens,
                    percent((dear - cost) / dear),
                    percent(margin),
                ),
                figures: BTreeMap::from([
                    ("tokens_per_success", json!(cost)),
                    ("compared_tokens_per_success", json!(dear)),
                    ("attempts_with_tokens", json!(cheap.with_tokens)),
                    ("compared_attempts_with_tokens", json!(g.with_tokens)),
                    ("swap_margin", json!(margin)),
                ]),
                attempts: cheap.ids().into_iter().chain(g.ids()).collect(),
            };
            self.report.proposals.push(proposal);
        }
    }

    /// The group of a model with enough attempts that report their tokens.
    fn priced(&self, level: u32, lane: Lane, model: &'a str) -> Option<&Group<'a>> {
        self.groups
            .get(&(level, lane.word(), model))
            .filter(|g| g.with_tokens >= self.min)
    }

    /// Models of the journal the matrix does not have in that lane, tried by the operator.
    fn place(&mut self) {
        let top = self.matrix.top_level();
        let floor = self.matrix.parameters.min_success;
        let mut placed = BTreeSet::new();
        for level in &self.matrix.levels {
            for lane in [Lane::Agent, Lane::Single] {
                for model in self.placed(level.number, lane) {
                    placed.insert((lane.word(), model));
                }
            }
        }
        let mut done = BTreeSet::new();
        // By level first: the lowest level that qualifies is proposed.
        for ((level, lane, model), g) in &self.groups {
            let (level, model) = (*level, *model);
            let lane = if *lane == "single" { "single" } else { "agent" };
            if placed.contains(&(lane, model)) || done.contains(&(lane, model)) || level >= top {
                continue;
            }
            let tried: Vec<&Attempt> = g
                .attempts
                .iter()
                .copied()
                .filter(|a| a.start.picked_by == "operator")
                .collect();
            let Some(tried) = group(tried) else {
                continue;
            };
            let n = tried.cell.attempts;
            if n < self.min {
                self.report.not_enough_data.push(NotEnough {
                    model: model.into(),
                    level,
                    lane,
                    attempts: n,
                    needed: self.min,
                });
                continue;
            }
            let rate = tried.cell.successes as f64 / n as f64;
            let reason = format!(
                "not in the matrix; picked by the operator at level {level}: success {} ({} of \
                 {n} attempts)",
                percent(rate),
                tried.cell.successes,
            );
            if rate < floor {
                self.report.notes.push(Note {
                    model: model.into(),
                    level,
                    lane,
                    message: format!("{reason}, under the floor {}", percent(floor)),
                    attempts: tried.ids(),
                });
                continue;
            }
            done.insert((lane, model));
            self.report.proposals.push(Proposal {
                kind: Kind::Place,
                model: Some(model.into()),
                level,
                lane,
                change: format!("add it at level {level}"),
                reason,
                figures: BTreeMap::from([
                    ("attempts", json!(n)),
                    ("successes", json!(tried.cell.successes)),
                    ("min_success", json!(floor)),
                ]),
                attempts: tried.ids(),
            });
        }
    }

    /// Availability is the model's, whatever the level of the task.
    fn retire(&mut self, kept: &[&Attempt], week: Timestamp) {
        let max = self.matrix.parameters.max_unavailable;
        for level in &self.matrix.levels {
            for lane in [Lane::Agent, Lane::Single] {
                let models = self.placed(level.number, lane);
                for model in &models {
                    let all: Vec<&&Attempt> = kept
                        .iter()
                        .filter(|a| a.start.model == *model && a.start.lane == lane.word())
                        .collect();
                    let outcome = |a: &Attempt, wanted: &str| {
                        a.finish.as_ref().is_some_and(|f| f.outcome == wanted)
                    };
                    let started = all.len() as u64;
                    let quota = all.iter().filter(|a| outcome(a, "quota")).count() as u64;
                    let recent: Vec<&&&Attempt> = all
                        .iter()
                        .filter(|a| instant_of(&a.start.at).is_some_and(|at| at >= week))
                        .collect();
                    // An attempt still running may yet answer, and a crash says nothing of the
                    // model.
                    let ended = recent
                        .iter()
                        .filter(|a| a.finish.is_some() && !outcome(a, "error"))
                        .count() as u64;
                    let silent = ended >= self.min && !recent.iter().any(|a| outcome(a, "done"));
                    let share = quota as f64 / started.max(1) as f64;
                    let unavailable = started >= self.min && share > max;
                    let mut reasons = Vec::new();
                    if unavailable {
                        reasons.push(format!(
                            "unavailable for {} of its attempts ({quota} of {started} ended by \
                             quota), over the maximum {}",
                            percent(share),
                            percent(max),
                        ));
                    }
                    if silent {
                        reasons.push(format!(
                            "no answer (outcome done) in {ended} finished attempts of the week"
                        ));
                    }
                    if reasons.is_empty() {
                        continue;
                    }
                    self.report.proposals.push(Proposal {
                        kind: Kind::Retire,
                        model: Some((*model).into()),
                        level: level.number,
                        lane: lane.word(),
                        change: format!("remove it from the {} lane", lane.word()),
                        reason: reasons.join("; "),
                        figures: BTreeMap::from([
                            ("started", json!(started)),
                            ("quota", json!(quota)),
                            ("max_unavailable", json!(max)),
                            ("finished_in_week", json!(ended)),
                        ]),
                        attempts: all.iter().map(|a| a.start.id.clone()).collect(),
                    });
                }
            }
        }
    }

    /// Every level needs a model in the agent lane ('routing check'): say so on the proposals
    /// that, applied together, would leave one without.
    fn emptied(&mut self) {
        for level in &self.matrix.levels {
            let placed = self.placed(level.number, Lane::Agent);
            let leaves = |p: &Proposal| {
                matches!(p.kind, Kind::MoveDown | Kind::MoveUp | Kind::Retire)
                    && p.level == level.number
                    && p.lane == Lane::Agent.word()
                    && p.model.as_deref().is_some_and(|m| placed.contains(&m))
            };
            let leaving: BTreeSet<&str> = self
                .report
                .proposals
                .iter()
                .filter(|p| leaves(p))
                .filter_map(|p| p.model.as_deref())
                .collect();
            if leaving.is_empty() || leaving.len() < placed.len() {
                continue;
            }
            let warning = if placed.len() == 1 {
                " (it is the only model of its level: add another one first)".to_string()
            } else {
                format!(
                    " (with the others, this leaves level {} without a model: add one first)",
                    level.number
                )
            };
            for p in self.report.proposals.iter_mut().filter(|p| leaves(p)) {
                p.change.push_str(&warning);
            }
        }
    }

    /// A wait: an attempt ended by `quota`, then the next attempt of the same task started much
    /// later. Only waits that ended this week are seen.
    fn waits(&mut self, attempts: &BTreeMap<String, Attempt>, week: Timestamp, now: Timestamp) {
        let max_hours = self.matrix.parameters.max_wait_hours;
        let max = SignedDuration::from_hours(max_hours);
        let mut tasks: BTreeMap<(&str, &str), Vec<(Timestamp, &Attempt)>> = BTreeMap::new();
        for a in attempts.values() {
            if let Some(at) = instant_of(&a.start.at).filter(|at| *at <= now) {
                tasks
                    .entry((&a.start.repo, &a.start.task))
                    .or_default()
                    .push((at, a));
            }
        }
        // Per level and lane: the attempts on each side of a wait, and the longest one.
        let mut waited: BTreeMap<(u32, &str), (Vec<String>, u64, i64)> = BTreeMap::new();
        for list in tasks.values_mut() {
            list.sort_by_key(|(at, a)| (*at, &a.start.id));
            let mut task_counted = BTreeSet::new();
            for pair in list.windows(2) {
                let ((_, before), (next_at, next)) = (&pair[0], &pair[1]);
                let Some(end) = before
                    .finish
                    .as_ref()
                    .filter(|f| f.outcome == "quota")
                    .and_then(|f| instant_of(&f.at))
                else {
                    continue;
                };
                let wait = next_at.duration_since(end);
                if *next_at < week || wait <= max {
                    continue;
                }
                let key = (before.start.level, before.start.lane.as_str());
                let entry = waited.entry(key).or_default();
                entry
                    .0
                    .extend([before.start.id.clone(), next.start.id.clone()]);
                entry.1 += u64::from(task_counted.insert(key));
                entry.2 = entry.2.max(wait.as_secs());
            }
        }
        for ((level, lane), (ids, tasks, longest)) in waited {
            if level > self.matrix.top_level() {
                continue;
            }
            let hours = longest as f64 / 3600.0;
            self.report.proposals.push(Proposal {
                kind: Kind::RaiseLoad,
                model: None,
                level,
                lane: if lane == "single" { "single" } else { "agent" },
                change: format!("add a model or an access at level {level}"),
                reason: format!(
                    "{tasks} task(s) waited more than {max_hours} h for a quota, the longest \
                     {hours:.1} h"
                ),
                figures: BTreeMap::from([
                    ("tasks", json!(tasks)),
                    ("longest_wait_hours", json!(hours)),
                    ("max_wait_hours", json!(max_hours)),
                ]),
                attempts: ids,
            });
        }
    }
}

#[cfg(test)]
mod tests;
