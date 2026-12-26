//! The follow-up table of `specs/spec-model-routing.md`: figures per (agent, language, level,
//! lane, model), over the attempts of one or several journals.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::event::{self, Start, Tokens};
use crate::journal::Content;
use crate::view::{self, Attempt};

/// A line left out: which journal (position in the input), which line, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub journal: usize,
    pub line: usize,
    pub why: String,
}

/// The attempts of several journals, taken as one.
///
/// An event found twice (a journal collected twice, or two snapshots of it) counts once. Attempt
/// identifiers are unique across machines: a second, different start or finish of an identifier
/// is left out and reported. Reviews are ordered by their time, so the latest verdict counts
/// whatever the order of the journals.
pub fn merge(journals: Vec<Content>) -> (BTreeMap<String, Attempt>, Vec<Skipped>) {
    let mut merged = Content::default();
    // The journal and line of each merged event, by its position.
    let mut origins = Vec::new();
    let mut seen = HashSet::new();
    let mut skipped = Vec::new();
    for (journal, content) in journals.into_iter().enumerate() {
        skipped.extend(content.skipped.into_iter().map(|(line, why)| Skipped {
            journal,
            line,
            why,
        }));
        for (line, event) in content.events {
            // An event that cannot be written back cannot be compared: keep it.
            if event.to_line().map_or(true, |text| seen.insert(text)) {
                merged.events.push((origins.len(), event));
                origins.push((journal, line));
            }
        }
    }
    let mut all = view::attempts(&mut merged);
    skipped.extend(merged.skipped.into_iter().map(|(position, why)| {
        let (journal, line) = origins[position];
        Skipped { journal, line, why }
    }));
    skipped.sort_by_key(|s| (s.journal, s.line));
    for attempt in all.values_mut() {
        attempt.reviews.sort_by_key(|r| event::instant(&r.at).ok());
        attempt.verdict = attempt.reviews.last().map(|r| r.verdict.clone());
    }
    (all, skipped)
}

/// Which attempts are counted; `None` keeps everything.
#[derive(Debug, Default)]
pub struct Filter {
    pub agent: Option<String>,
    pub language: Option<String>,
    pub level: Option<u32>,
    pub model: Option<String>,
    /// The `type` of the task.
    pub kind: Option<String>,
    /// Attempts started at this instant or later.
    pub since: Option<jiff::Timestamp>,
}

impl Filter {
    fn keeps(&self, attempt: &Attempt) -> bool {
        let s = &attempt.start;
        let is =
            |wanted: &Option<String>, value: &str| wanted.as_deref().is_none_or(|w| w == value);
        is(&self.agent, &s.agent)
            && is(&self.language, &s.language)
            && is(&self.model, &s.model)
            && is(&self.kind, &s.kind)
            && self.level.is_none_or(|level| level == s.level)
            && self
                .since
                .is_none_or(|since| event::instant(&s.at).is_ok_and(|at| at >= since))
    }
}

/// The start of the day `YYYY-MM-DD`, UTC.
pub fn day(value: &str) -> Result<jiff::Timestamp, String> {
    Some(value)
        .filter(|v| v.len() == 10)
        .and_then(|v| format!("{v}T00:00:00Z").parse().ok())
        .ok_or_else(|| "the date must be YYYY-MM-DD".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Interval {
    pub low: f64,
    pub high: f64,
}

/// Wilson score interval at 95 % of `successes` out of `n`; `None` without any trial.
pub fn wilson(successes: u64, n: u64) -> Option<Interval> {
    const Z: f64 = 1.959_963_984_540_054;
    if n == 0 {
        return None;
    }
    let n = n as f64;
    let p = successes as f64 / n;
    let z2 = Z * Z;
    let scale = 1.0 + z2 / n;
    let centre = (p + z2 / (2.0 * n)) / scale;
    let half = Z / scale * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    Some(Interval {
        low: (centre - half).max(0.0),
        high: (centre + half).min(1.0),
    })
}

/// One row of the follow-up table. Rates are from 0 to 1, `None` when nothing can be divided.
///
/// Except `started`, `quota`, `errors`, `unfinished` and `unavailability`, every figure is over
/// the finished attempts whose outcome is neither `quota` nor `error`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cell {
    pub agent: String,
    pub language: String,
    pub level: u32,
    pub lane: String,
    pub model: String,
    pub started: u64,
    pub unfinished: u64,
    pub quota: u64,
    pub errors: u64,
    pub attempts: u64,
    /// Attempts without any review: they are not successes.
    pub unreviewed: u64,
    /// Accepted by the last review, without escalation.
    pub successes: u64,
    pub success_rate: Option<f64>,
    pub success_interval: Option<Interval>,
    /// Tests green first time, and no review asking for changes or rejecting.
    pub first_passes: u64,
    pub first_pass_rate: Option<f64>,
    /// Mean per attempt of the reviews asking for changes or rejecting, plus the retries.
    pub back_and_forths: Option<f64>,
    pub escalations: u64,
    pub escalation_rate: Option<f64>,
    /// Median of input + output over the attempts that report both.
    pub tokens_median: Option<f64>,
    /// Attempts left out of the token figures.
    pub tokens_unknown: u64,
    /// Tokens of the attempts that report them, divided by the successes among those.
    pub tokens_per_success: Option<f64>,
    /// `quota` / `started`.
    pub unavailability: Option<f64>,
}

#[derive(Default)]
struct Tally {
    started: u64,
    unfinished: u64,
    quota: u64,
    errors: u64,
    attempts: u64,
    unreviewed: u64,
    successes: u64,
    first_passes: u64,
    back_and_forths: u64,
    escalations: u64,
    tokens: Vec<u64>,
    tokens_unknown: u64,
    successes_with_tokens: u64,
}

impl Tally {
    fn add(&mut self, attempt: &Attempt) {
        self.started += 1;
        let Some(finish) = &attempt.finish else {
            self.unfinished += 1;
            return;
        };
        match finish.outcome.as_str() {
            "quota" => self.quota += 1,
            "error" => self.errors += 1,
            _ => {
                let changes = attempt
                    .reviews
                    .iter()
                    .filter(|r| r.verdict != "accepted")
                    .count() as u64;
                let success = attempt.verdict.as_deref() == Some("accepted") && !finish.escalated;
                self.attempts += 1;
                self.unreviewed += u64::from(attempt.reviews.is_empty());
                self.successes += u64::from(success);
                self.first_passes += u64::from(finish.tests_first_pass && changes == 0);
                self.back_and_forths += changes + finish.attempts.saturating_sub(1);
                self.escalations += u64::from(finish.escalated);
                match (finish.tokens_in, finish.tokens_out) {
                    (Tokens::Count(i), Tokens::Count(o)) => {
                        self.tokens.push(i.saturating_add(o));
                        self.successes_with_tokens += u64::from(success);
                    }
                    _ => self.tokens_unknown += 1,
                }
            }
        }
    }
}

fn ratio(part: u64, whole: u64) -> Option<f64> {
    (whole > 0).then_some(part as f64 / whole as f64)
}

fn median(values: &mut [u64]) -> Option<f64> {
    values.sort_unstable();
    let high = *values.get(values.len() / 2)?;
    let low = values[(values.len() - 1) / 2];
    Some((low as f64 + high as f64) / 2.0)
}

/// The cells of the attempts kept by `filter`, sorted by agent, language, level, lane and model.
pub fn table<'a>(attempts: impl IntoIterator<Item = &'a Attempt>, filter: &Filter) -> Vec<Cell> {
    cells(attempts, filter, |s| (&s.agent, &s.language))
}

/// As `table`, with every agent and language together: one row per level, lane and model.
pub fn by_model<'a>(attempts: impl IntoIterator<Item = &'a Attempt>, filter: &Filter) -> Vec<Cell> {
    cells(attempts, filter, |_| ("all", "all"))
}

fn cells<'a>(
    attempts: impl IntoIterator<Item = &'a Attempt>,
    filter: &Filter,
    who: fn(&'a Start) -> (&'a str, &'a str),
) -> Vec<Cell> {
    let mut tallies: BTreeMap<(&str, &str, u32, &str, &str), Tally> = BTreeMap::new();
    for attempt in attempts.into_iter().filter(|a| filter.keeps(a)) {
        let s = &attempt.start;
        let (agent, language) = who(s);
        tallies
            .entry((agent, language, s.level, &s.lane, &s.model))
            .or_default()
            .add(attempt);
    }
    tallies
        .into_iter()
        .map(|((agent, language, level, lane, model), mut t)| {
            let spent = t.tokens.iter().fold(0u64, |sum, n| sum.saturating_add(*n));
            Cell {
                agent: agent.into(),
                language: language.into(),
                level,
                lane: lane.into(),
                model: model.into(),
                started: t.started,
                unfinished: t.unfinished,
                quota: t.quota,
                errors: t.errors,
                attempts: t.attempts,
                unreviewed: t.unreviewed,
                successes: t.successes,
                success_rate: ratio(t.successes, t.attempts),
                success_interval: wilson(t.successes, t.attempts),
                first_passes: t.first_passes,
                first_pass_rate: ratio(t.first_passes, t.attempts),
                back_and_forths: ratio(t.back_and_forths, t.attempts),
                escalations: t.escalations,
                escalation_rate: ratio(t.escalations, t.attempts),
                tokens_median: median(&mut t.tokens),
                tokens_unknown: t.tokens_unknown,
                tokens_per_success: ratio(spent, t.successes_with_tokens),
                unavailability: ratio(t.quota, t.started),
            }
        })
        .collect()
}

/// The column names of the follow-up table.
pub const HEADERS: [&str; 14] = [
    "AGENT",
    "LANGUAGE",
    "LEVEL",
    "LANE",
    "MODEL",
    "ATTEMPTS",
    "SUCCESS",
    "95% INTERVAL",
    "FIRST PASS",
    "BACK-AND-FORTHS",
    "ESCALATIONS",
    "MEDIAN TOKENS",
    "TOKENS PER SUCCESS",
    "UNAVAILABILITY",
];

const NONE: &str = "n/a";

fn share(rate: Option<f64>, part: u64, whole: u64) -> String {
    rate.map_or_else(
        || NONE.into(),
        |r| format!("{:.0}% ({part}/{whole})", r * 100.0),
    )
}

/// The printed values of a cell, escaped, in the order of `HEADERS`.
pub fn row(c: &Cell) -> [String; 14] {
    let success = share(c.success_rate, c.successes, c.attempts);
    let success = if c.unreviewed > 0 {
        format!("{success}, {} unreviewed", c.unreviewed)
    } else {
        success
    };
    let median = c
        .tokens_median
        .map_or_else(|| NONE.into(), |n| format!("{n:.0}"));
    [
        view::escape(&c.agent),
        view::escape(&c.language),
        c.level.to_string(),
        view::escape(&c.lane),
        view::escape(&c.model),
        c.attempts.to_string(),
        success,
        c.success_interval.map_or_else(
            || NONE.into(),
            |i| format!("{:.0}-{:.0}%", i.low * 100.0, i.high * 100.0),
        ),
        share(c.first_pass_rate, c.first_passes, c.attempts),
        c.back_and_forths
            .map_or_else(|| NONE.into(), |n| format!("{n:.2}")),
        share(c.escalation_rate, c.escalations, c.attempts),
        format!("{median} ({} unknown)", c.tokens_unknown),
        c.tokens_per_success
            .map_or_else(|| NONE.into(), |n| format!("{n:.0}")),
        share(c.unavailability, c.quota, c.started),
    ]
}

/// A plain table with text headers, one row per cell, without colour.
pub fn text(cells: &[Cell]) -> String {
    if cells.is_empty() {
        return "No attempt matches.\n".into();
    }
    let mut rows = vec![HEADERS.map(String::from)];
    rows.extend(cells.iter().map(row));
    let widths: [usize; 14] = std::array::from_fn(|column| {
        rows.iter()
            .map(|r| r[column].chars().count())
            .max()
            .unwrap_or(0)
    });
    let mut out = String::new();
    for r in rows {
        let line: Vec<String> = r
            .iter()
            .zip(widths)
            .map(|(value, width)| format!("{value:<width$}"))
            .collect();
        out.push_str(line.join("  ").trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Event;

    fn start(id: &str, at: &str, model: &str) -> String {
        format!(
            r#"{{"v":1,"event":"start","id":"{id}","at":"{at}","task":"T1","repo":"acme/demo","type":"code","level":2,"model":"{model}","agent":"dev-back","language":"rust","lane":"agent","picked_by":"matrix"}}"#
        )
    }

    /// `tokens` is written as is: a number or `"unknown"`.
    fn finish(id: &str, outcome: &str, green: bool, tries: u64, up: bool, tokens: &str) -> String {
        format!(
            r#"{{"v":1,"event":"finish","id":"{id}","at":"2026-12-22T11:00:00Z","outcome":"{outcome}","tests_first_pass":{green},"attempts":{tries},"escalated":{up},"tokens_in":{tokens},"tokens_out":0}}"#
        )
    }

    fn review(id: &str, at: &str, verdict: &str) -> String {
        format!(
            r#"{{"v":1,"event":"review","id":"{id}","at":"{at}","verdict":"{verdict}","reviewer":"operator"}}"#
        )
    }

    fn journal(lines: &[String]) -> Content {
        let mut content = Content::default();
        for (index, line) in lines.iter().enumerate() {
            let event = Event::from_line(line.as_bytes()).unwrap();
            content.events.push((index + 1, event));
        }
        content
    }

    /// Six attempts of one cell: two successes (one after changes), an escalation, an unfinished
    /// one, a quota and a crash.
    fn fixed() -> Vec<String> {
        let at = "2026-12-22T10:00:00Z";
        let later = "2026-12-22T12:00:00Z";
        let mut lines: Vec<String> = ["a", "b", "c", "d", "e", "f"]
            .iter()
            .map(|id| start(id, at, "acme/m@1"))
            .collect();
        lines.extend([
            finish("a", "done", true, 1, false, "100"),
            review("a", later, "accepted"),
            finish("b", "done", true, 3, false, "\"unknown\""),
            review("b", later, "changes"),
            review("b", "2026-12-22T13:00:00Z", "accepted"),
            finish("c", "gave-up", false, 2, true, "400"),
            review("c", later, "rejected"),
            finish("d", "quota", false, 1, false, "7000"),
            finish("e", "error", false, 1, false, "9000"),
        ]);
        lines
    }

    fn close(value: Option<f64>, expected: f64) {
        let value = value.expect("a figure");
        assert!((value - expected).abs() < 1e-4, "{value} != {expected}");
    }

    #[test]
    fn every_figure_of_a_cell() {
        let (all, skipped) = merge(vec![journal(&fixed())]);
        assert!(skipped.is_empty());
        let cells = table(all.values(), &Filter::default());
        assert_eq!(cells.len(), 1);
        let c = &cells[0];
        assert_eq!((c.started, c.quota, c.errors, c.unfinished), (6, 1, 1, 1));
        assert_eq!((c.attempts, c.successes, c.unreviewed), (3, 2, 0));
        assert_eq!((c.first_passes, c.escalations), (1, 1));
        close(c.success_rate, 2.0 / 3.0);
        close(c.first_pass_rate, 1.0 / 3.0);
        // a: 0; b: 1 change + 2 retries; c: 1 rejection + 1 retry.
        close(c.back_and_forths, 5.0 / 3.0);
        close(c.escalation_rate, 1.0 / 3.0);
        // 100 and 400; `b` is unknown, quota and error are ignored.
        close(c.tokens_median, 250.0);
        assert_eq!(c.tokens_unknown, 1);
        close(c.tokens_per_success, 500.0);
        close(c.unavailability, 1.0 / 6.0);
        let interval = c.success_interval.unwrap();
        close(Some(interval.low), 0.207_655);
        close(Some(interval.high), 0.938_510);
    }

    #[test]
    fn wilson_at_the_ends_and_without_trials() {
        assert_eq!(wilson(0, 0), None);
        let none = wilson(0, 10).unwrap();
        close(Some(none.low), 0.0);
        close(Some(none.high), 0.277_533);
        let all = wilson(10, 10).unwrap();
        close(Some(all.low), 0.722_467);
        close(Some(all.high), 1.0);
    }

    #[test]
    fn a_cell_with_only_quota_has_no_rate() {
        let lines = [
            start("a", "2026-12-22T10:00:00Z", "acme/m@1"),
            finish("a", "quota", false, 1, false, "\"unknown\""),
        ];
        let (all, _) = merge(vec![journal(&lines)]);
        let cells = table(all.values(), &Filter::default());
        let c = &cells[0];
        assert_eq!(
            (c.attempts, c.success_rate, c.tokens_median),
            (0, None, None)
        );
        assert_eq!(c.success_interval, None);
        close(c.unavailability, 1.0);
        assert!(text(&cells).contains("100% (1/1)"));
    }

    #[test]
    fn merged_journals_count_each_event_once() {
        let lines = fixed();
        let once = table(merge(vec![journal(&lines)]).0.values(), &Filter::default());
        // The same journal twice, then an older snapshot of it.
        let (all, skipped) = merge(vec![journal(&lines), journal(&lines), journal(&lines[..8])]);
        assert!(skipped.is_empty(), "{skipped:?}");
        assert_eq!(table(all.values(), &Filter::default()), once);
    }

    #[test]
    fn journals_complete_each_other_in_any_order() {
        let at = "2026-12-22T10:00:00Z";
        let reviews = journal(&[
            review("a", "2026-12-22T13:00:00Z", "accepted"),
            review("zz", at, "accepted"),
        ]);
        let attempts = journal(&[
            start("a", at, "acme/m@1"),
            finish("a", "done", true, 1, false, "1"),
            review("a", "2026-12-22T12:00:00Z", "rejected"),
            start("a", at, "acme/other@1"),
        ]);
        let (all, skipped) = merge(vec![reviews, attempts]);
        assert_eq!(all["a"].verdict.as_deref(), Some("accepted"));
        let places: Vec<(usize, usize)> = skipped.iter().map(|s| (s.journal, s.line)).collect();
        assert_eq!(places, [(0, 2), (1, 4)]);
    }

    #[test]
    fn filters_and_cells() {
        let lines = [
            start("a", "2026-12-21T23:59:59Z", "acme/m@1"),
            start("b", "2026-12-22T00:00:00Z", "acme/n@1"),
        ];
        let (all, _) = merge(vec![journal(&lines)]);
        let count = |filter: Filter| table(all.values(), &filter).len();
        assert_eq!(count(Filter::default()), 2);
        let since = Some(day("2026-12-22").unwrap());
        assert_eq!(
            count(Filter {
                since,
                ..Filter::default()
            }),
            1
        );
        let some = |v: &str| Some(v.to_string());
        for (filter, expected) in [
            (
                Filter {
                    model: some("acme/m@1"),
                    ..Filter::default()
                },
                1,
            ),
            (
                Filter {
                    agent: some("fixer"),
                    ..Filter::default()
                },
                0,
            ),
            (
                Filter {
                    language: some("rust"),
                    ..Filter::default()
                },
                2,
            ),
            (
                Filter {
                    kind: some("docs"),
                    ..Filter::default()
                },
                0,
            ),
            (
                Filter {
                    level: Some(3),
                    ..Filter::default()
                },
                0,
            ),
        ] {
            assert_eq!(count(filter), expected);
        }
        for bad in ["2026-13-01", "2026-12-1", "yesterday", "2026-12-22T00"] {
            assert!(day(bad).is_err(), "{bad}");
        }
    }
}
