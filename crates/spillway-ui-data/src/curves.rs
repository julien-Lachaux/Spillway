//! The CPU and memory history fetched for the charts, in memory only.
//!
//! Times are seconds since the epoch. The environment counts its steps from the `from` it is
//! given, so every range asked for starts on a multiple of the step: answers then merge.
//!
//! To draw a curve: [`CurveCache::missing`], then `environment.history` for each range and
//! [`CurveCache::insert`], then [`CurveCache::points`].

use std::collections::{BTreeMap, HashMap};

use spillway_common::environment::{History, HistoryPoint};

use crate::{name, Error};

/// Points of one answer, by the contract.
const MAX_ANSWER_POINTS: i64 = 2000;
const MAX_POINTS: usize = 200_000;
/// The collector writes a minute once it is over: the last ones are asked again.
const SETTLE_SECONDS: i64 = 120;
/// Ten years: more than any retention, and it bounds the number of ranges asked for.
const MAX_PERIOD: i64 = 10 * 366 * 86_400;
/// The last second a time of the contract can name (year 9999).
const MAX_TIME: i64 = 253_402_300_799;

/// `[from, to)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub from: i64,
    pub to: i64,
}

/// The smallest step, in whole minutes, that shows `seconds` in one answer.
pub fn step_for(seconds: u64) -> u64 {
    seconds
        .div_ceil(MAX_ANSWER_POINTS as u64)
        .div_ceil(60)
        .max(1)
        .saturating_mul(60)
}

#[derive(Default)]
struct Series {
    points: BTreeMap<i64, HistoryPoint>,
    /// Sorted, disjoint ranges already fetched and complete.
    covered: Vec<Range>,
    used: u64,
}

pub struct CurveCache {
    series: HashMap<(String, i64), Series>,
    clock: u64,
    limit: usize,
}

impl Default for CurveCache {
    fn default() -> Self {
        Self {
            series: HashMap::new(),
            clock: 0,
            limit: MAX_POINTS,
        }
    }
}

/// The step in seconds and the period widened to whole steps.
fn align(period: Range, step: u64) -> Result<(i64, Range), Error> {
    let refused = || Error::Invalid("refused period or step".into());
    let step = i64::try_from(step)
        .ok()
        .filter(|s| *s >= 60 && *s % 60 == 0 && *s <= MAX_PERIOD)
        .ok_or_else(refused)?;
    let Range { from, to } = period;
    if from < 0 || to <= from || to > MAX_TIME || to - from > MAX_PERIOD {
        return Err(refused());
    }
    let from = from - from % step;
    let to = (to + step - 1) / step * step;
    Ok((step, Range { from, to }))
}

impl CurveCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// What to ask the environment to show `period` at `step` (whole minutes).
    pub fn missing(
        &self,
        environment: &str,
        period: Range,
        step: u64,
    ) -> Result<Vec<Range>, Error> {
        let environment = name::environment(environment)?;
        let (step, period) = align(period, step)?;
        let covered = self
            .series
            .get(&(environment.to_owned(), step))
            .map_or(&[][..], |s| &s.covered);
        let mut holes = Vec::new();
        let mut at = period.from;
        for range in covered {
            if range.to > at && range.from < period.to {
                if range.from > at {
                    holes.push(Range {
                        from: at,
                        to: range.from,
                    });
                }
                at = range.to;
            }
        }
        if at < period.to {
            holes.push(Range {
                from: at,
                to: period.to,
            });
        }
        let longest = step * MAX_ANSWER_POINTS;
        Ok(holes
            .into_iter()
            .flat_map(|hole| {
                (hole.from..hole.to)
                    .step_by(longest as usize)
                    .map(move |from| Range {
                        from,
                        to: hole.to.min(from + longest),
                    })
            })
            .collect())
    }

    /// Keep the answer to `asked`, one of the ranges of [`CurveCache::missing`], received at
    /// `now`. The answer comes from an environment: it is checked, and refused whole.
    pub fn insert(
        &mut self,
        environment: &str,
        asked: Range,
        step: u64,
        answer: &History,
        now: i64,
    ) -> Result<(), Error> {
        let environment = name::environment(environment)?;
        let (seconds, aligned) = align(asked, step)?;
        let refused = |why: &str| Err(Error::Invalid(format!("refused history: {why}")));
        if aligned != asked {
            return refused("the range is not aligned on the step");
        }
        if answer.step != step {
            return refused("the step is not the one asked for");
        }
        if answer.points.len() > MAX_ANSWER_POINTS as usize {
            return refused("too many points");
        }
        let mut points = Vec::with_capacity(answer.points.len());
        for point in &answer.points {
            let Ok(time) = point.time.parse::<jiff::Timestamp>() else {
                return refused("unreadable time");
            };
            if !(point.cpu_percent_mean.is_finite() && point.cpu_percent_max.is_finite()) {
                return refused("a value is not a number");
            }
            let at = time.as_second();
            if (asked.from..asked.to).contains(&at) && (at - asked.from) % seconds == 0 {
                // Written again: the text received may carry an annotation of any length.
                let point = HistoryPoint {
                    time: time.to_string(),
                    ..point.clone()
                };
                points.push((at, point));
            }
        }

        self.clock += 1;
        let series = self
            .series
            .entry((environment.to_owned(), seconds))
            .or_default();
        series.used = self.clock;
        let stale: Vec<i64> = series
            .points
            .range(asked.from..asked.to)
            .map(|(time, _)| *time)
            .collect();
        for time in stale {
            series.points.remove(&time);
        }
        series.points.extend(points);
        let settled = now.saturating_sub(SETTLE_SECONDS).max(0);
        cover(
            &mut series.covered,
            Range {
                from: asked.from,
                to: asked.to.min(settled - settled % seconds),
            },
        );
        self.evict();
        Ok(())
    }

    /// The points held for `period`, in order. A time without a point is a gap.
    pub fn points(
        &mut self,
        environment: &str,
        period: Range,
        step: u64,
    ) -> Result<Vec<HistoryPoint>, Error> {
        let environment = name::environment(environment)?;
        let (step, period) = align(period, step)?;
        self.clock += 1;
        let Some(series) = self.series.get_mut(&(environment.to_owned(), step)) else {
            return Ok(Vec::new());
        };
        series.used = self.clock;
        Ok(series
            .points
            .range(period.from..period.to)
            .map(|(_, point)| point.clone())
            .collect())
    }

    /// Drop what is held for an environment: removed from the list, or to fetch it all again.
    pub fn forget(&mut self, environment: &str) {
        self.series.retain(|(name, _), _| name != environment);
    }

    /// The series used least recently go first; the last one stays.
    fn evict(&mut self) {
        let mut total: usize = self.series.values().map(|s| s.points.len()).sum();
        while total > self.limit && self.series.len() > 1 {
            let oldest = self
                .series
                .iter()
                .min_by_key(|(_, s)| s.used)
                .map(|(key, _)| key.clone());
            let Some(gone) = oldest.and_then(|key| self.series.remove(&key)) else {
                break;
            };
            total -= gone.points.len();
        }
    }
}

/// Add `new` to sorted disjoint ranges, joining those that touch.
fn cover(covered: &mut Vec<Range>, mut new: Range) {
    if new.to <= new.from {
        return;
    }
    covered.retain(|old| {
        let apart = old.to < new.from || old.from > new.to;
        if !apart {
            new.from = new.from.min(old.from);
            new.to = new.to.max(old.to);
        }
        apart
    });
    let at = covered.partition_point(|old| old.from < new.from);
    covered.insert(at, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-22T00:00:00Z.
    const START: i64 = 1_797_897_600;
    const LATER: i64 = START + 100 * 86_400;

    fn range(from: i64, to: i64) -> Range {
        Range {
            from: START + from,
            to: START + to,
        }
    }

    fn point(at: i64, cpu: f64) -> HistoryPoint {
        HistoryPoint {
            time: jiff::Timestamp::from_second(START + at)
                .unwrap()
                .to_string(),
            cpu_percent_mean: cpu,
            cpu_percent_max: cpu,
            mem_used_bytes_mean: 1,
            mem_used_bytes_max: 1,
        }
    }

    fn answer(step: u64, points: Vec<HistoryPoint>) -> History {
        History {
            from: String::new(),
            to: String::new(),
            step,
            points,
        }
    }

    fn times(points: &[HistoryPoint]) -> Vec<String> {
        points.iter().map(|p| p.time.clone()).collect()
    }

    #[test]
    fn steps_are_whole_minutes_that_fit_one_answer() {
        assert_eq!(step_for(0), 60);
        assert_eq!(step_for(120_000), 60);
        assert_eq!(step_for(120_001), 120);
        assert_eq!(step_for(30 * 86_400), 1320);
    }

    #[test]
    fn only_the_holes_are_asked_for_and_gaps_stay() {
        let mut cache = CurveCache::new();
        let all = range(0, 600);
        assert_eq!(cache.missing("a", all, 60).unwrap(), [all]);
        // Unaligned bounds are widened to whole steps.
        assert_eq!(cache.missing("a", range(1, 599), 60).unwrap(), [all]);

        let middle = range(120, 300);
        let points = vec![point(120, 1.0), point(240, 2.0)];
        cache
            .insert("a", middle, 60, &answer(60, points), LATER)
            .unwrap();
        assert_eq!(
            cache.missing("a", all, 60).unwrap(),
            [range(0, 120), range(300, 600)]
        );
        for hole in [range(0, 120), range(300, 600)] {
            cache
                .insert("a", hole, 60, &answer(60, vec![]), LATER)
                .unwrap();
        }
        assert_eq!(cache.missing("a", all, 60).unwrap(), []);
        let held = cache.points("a", all, 60).unwrap();
        assert_eq!(times(&held), times(&[point(120, 0.0), point(240, 0.0)]));
        // Another environment or step knows nothing.
        assert_eq!(cache.missing("b", all, 60).unwrap(), [all]);
        assert_eq!(cache.missing("a", all, 120).unwrap(), [all]);
        cache.forget("a");
        assert_eq!(cache.missing("a", all, 60).unwrap(), [all]);
    }

    #[test]
    fn a_long_hole_is_cut_in_answers_of_2000_points() {
        let cache = CurveCache::new();
        let ranges = cache.missing("a", range(0, 4001 * 60), 60).unwrap();
        assert_eq!(
            ranges,
            [
                range(0, 2000 * 60),
                range(2000 * 60, 4000 * 60),
                range(4000 * 60, 4001 * 60)
            ]
        );
    }

    #[test]
    fn the_last_minutes_are_asked_again_and_replaced() {
        let mut cache = CurveCache::new();
        let all = range(0, 600);
        let first = answer(60, vec![point(480, 1.0), point(540, 1.0)]);
        cache.insert("a", all, 60, &first, START + 600).unwrap();
        assert_eq!(cache.missing("a", all, 60).unwrap(), [range(480, 600)]);
        assert_eq!(cache.points("a", all, 60).unwrap().len(), 2);

        let second = answer(60, vec![point(540, 9.0)]);
        cache
            .insert("a", range(480, 600), 60, &second, LATER)
            .unwrap();
        assert_eq!(cache.points("a", all, 60).unwrap(), [point(540, 9.0)]);
        assert_eq!(cache.missing("a", all, 60).unwrap(), []);
    }

    #[test]
    fn answers_are_checked() {
        let mut cache = CurveCache::new();
        let all = range(0, 600);
        let mut unreadable = point(0, 1.0);
        unreadable.time = "yesterday".into();
        for bad in [
            answer(120, vec![]),
            answer(60, vec![point(0, f64::NAN)]),
            answer(60, vec![unreadable]),
            answer(60, vec![point(0, 1.0); 2001]),
        ] {
            assert!(cache.insert("a", all, 60, &bad, LATER).is_err());
        }
        assert!(cache
            .insert("a", range(1, 600), 60, &answer(60, vec![]), LATER)
            .is_err());
        assert_eq!(cache.missing("a", all, 60).unwrap(), [all]);

        // Outside the range, or off the grid: dropped.
        let stray = vec![point(-60, 1.0), point(90, 1.0), point(600, 1.0)];
        cache
            .insert("a", all, 60, &answer(60, stray), LATER)
            .unwrap();
        assert_eq!(cache.points("a", all, 60).unwrap(), []);
    }

    #[test]
    fn wrong_periods_and_steps_are_refused() {
        let cache = CurveCache::new();
        for step in [0, 30, 90, u64::MAX] {
            assert!(cache.missing("a", range(0, 60), step).is_err(), "{step}");
        }
        for (from, to) in [
            (0, 0),
            (60, 0),
            (-1, 60),
            (0, i64::MAX),
            (0, MAX_PERIOD + 1),
        ] {
            assert!(cache.missing("a", Range { from, to }, 60).is_err());
        }
    }

    #[test]
    fn the_least_recently_used_series_goes_first() {
        let mut cache = CurveCache {
            limit: 2,
            ..CurveCache::default()
        };
        let all = range(0, 120);
        let one = || answer(60, vec![point(0, 1.0)]);
        cache.insert("a", all, 60, &one(), LATER).unwrap();
        cache.insert("b", all, 60, &one(), LATER).unwrap();
        cache.points("a", all, 60).unwrap();
        cache.insert("c", all, 60, &one(), LATER).unwrap();
        assert_eq!(cache.points("a", all, 60).unwrap().len(), 1);
        assert_eq!(cache.points("b", all, 60).unwrap(), []);
        assert_eq!(cache.missing("b", all, 60).unwrap(), [all]);
    }
}
