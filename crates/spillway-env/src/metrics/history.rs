//! `environment.history`: the records of a period, gathered per step.
//!
//! An answer holds at most [`MAX_POINTS`] points. A step too small for the period is raised to
//! the smallest whole number of minutes that fits, and the answer says which step was used.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{History, HistoryPoint};
use spillway_common::request::Request;
use spillway_engine::Timestamp;

use super::store::{self, Record};
use crate::machine::Machine;

const MIN_STEP: u64 = 60;
const MAX_POINTS: u64 = 2000;
/// Day files read at most: the longest retention, and some room.
const MAX_FILES: usize = 400;

/// What follows `environment history` on the command line.
pub fn from_cli(rest: &[&str]) -> Result<Map<String, Value>, String> {
    let mut args = Map::new();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        let name = match *word {
            "--from" => "from",
            "--to" => "to",
            "--step" => "step",
            other => return Err(format!("unexpected argument {other:?}")),
        };
        let value = words
            .next()
            .ok_or_else(|| format!("{word} needs a value"))?;
        let value = match name {
            "step" => json!(value
                .parse::<u64>()
                .map_err(|_| "--step is a number of seconds")?),
            _ => json!(value),
        };
        if args.insert(name.into(), value).is_some() {
            return Err(format!("{word} is given twice"));
        }
    }
    Ok(args)
}

#[derive(Debug, PartialEq)]
struct Period {
    from: Timestamp,
    to: Timestamp,
    step: u64,
}

impl Period {
    fn check(request: &Request) -> Result<Self, ContractError> {
        request.allow_args(&["from", "to", "step"])?;
        let instant = |name: &str| {
            let text = request.args.get(name).and_then(Value::as_str);
            text.and_then(Timestamp::parse).ok_or_else(|| {
                ContractError::invalid(format!(
                    "`{name}` must be a time such as 2026-01-31T09:30:00Z"
                ))
            })
        };
        let (from, to) = (instant("from")?, instant("to")?);
        let length = to.unix_seconds() - from.unix_seconds();
        let Ok(length @ 1..) = u64::try_from(length) else {
            return Err(ContractError::invalid("`to` must be after `from`"));
        };
        let asked = match request.args.get("step") {
            None | Some(Value::Null) => MIN_STEP,
            Some(value) => value.as_u64().filter(|s| *s >= MIN_STEP).ok_or_else(|| {
                ContractError::invalid(format!(
                    "`step` must be a number of seconds, {MIN_STEP} at least"
                ))
            })?,
        };
        let smallest = length.div_ceil(MAX_POINTS);
        let step = if asked >= smallest {
            asked
        } else {
            smallest.div_ceil(MIN_STEP) * MIN_STEP
        };
        Ok(Self { from, to, step })
    }
}

#[derive(Default)]
struct Sum {
    cpu: f64,
    cpu_max: f64,
    mem: u128,
    mem_max: u64,
    samples: u64,
}

impl Sum {
    fn add(&mut self, record: &Record) {
        let weight = record.samples;
        self.cpu += record.cpu_mean * f64::from(weight);
        self.cpu_max = self.cpu_max.max(record.cpu_max);
        self.mem += u128::from(record.mem_mean) * u128::from(weight);
        self.mem_max = self.mem_max.max(record.mem_max);
        self.samples += u64::from(weight);
    }
}

/// A step without a record has no point. An unreadable file is reported and left out.
fn gather(dir: &Path, period: &Period) -> Result<Vec<HistoryPoint>, ContractError> {
    let (from, to) = (period.from.unix_seconds(), period.to.unix_seconds());
    let step = i64::try_from(period.step).unwrap_or(i64::MAX);
    let mut days = store::days(dir).map_err(|e| {
        ContractError::new(ErrorCode::Internal, format!("cannot list the metrics: {e}"))
    })?;
    days.retain(|(day, _)| (store::day_of(from)..=store::day_of(to - 1)).contains(day));
    // The most recent ones, should there be more than any retention leaves.
    let skipped = days.len().saturating_sub(MAX_FILES);
    let mut steps: BTreeMap<i64, Sum> = BTreeMap::new();
    for (day, path) in days.into_iter().skip(skipped) {
        let records = match store::read(&path, day) {
            Ok(records) => records,
            Err(e) => {
                crate::log(&format!("warning: cannot read {}: {e}", path.display()));
                continue;
            }
        };
        for record in records.iter().filter(|r| (from..to).contains(&r.time)) {
            let at = (record.time - from) / step;
            steps.entry(at).or_default().add(record);
        }
    }
    let points = steps.into_iter().filter_map(|(at, sum)| {
        let weight = u128::from(sum.samples);
        Some(HistoryPoint {
            time: Timestamp::from_unix(from + at * step)?.to_string(),
            cpu_percent_mean: (sum.cpu / sum.samples as f64 * 10.0).round() / 10.0,
            cpu_percent_max: sum.cpu_max,
            mem_used_bytes_mean: u64::try_from(sum.mem.checked_div(weight)?).ok()?,
            mem_used_bytes_max: sum.mem_max,
        })
    });
    Ok(points.collect())
}

pub fn run(machine: &Machine, request: &Request) -> Result<History, ContractError> {
    let period = Period::check(request)?;
    let dir = super::dir(machine).ok_or_else(|| {
        ContractError::new(
            ErrorCode::Internal,
            "the home folder of the account is not known",
        )
    })?;
    Ok(History {
        points: gather(&dir, &period)?,
        from: period.from.to_string(),
        to: period.to.to_string(),
        step: period.step,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-22T00:00:00Z.
    const START: i64 = 1_797_897_600;

    fn period(args: Value) -> Result<Period, ContractError> {
        let Value::Object(args) = args else {
            unreachable!()
        };
        Period::check(&Request {
            command: "environment.history".into(),
            actor: Default::default(),
            args,
        })
    }

    fn step(to: &str, asked: Option<u64>) -> u64 {
        let args = json!({"from": "2026-12-01T00:00:00Z", "to": to, "step": asked});
        period(args).unwrap().step
    }

    #[test]
    fn the_step_gives_2000_points_at_most() {
        // 2000 minutes exactly, then one second more.
        assert_eq!(step("2026-12-02T09:20:00Z", None), 60);
        assert_eq!(step("2026-12-02T09:20:01Z", None), 120);
        assert_eq!(step("2026-12-02T09:20:01Z", Some(90)), 90);
        assert_eq!(step("2026-12-31T00:00:00Z", Some(60)), 1320);
        assert_eq!(step("2026-12-31T00:00:00Z", Some(3600)), 3600);
        assert!(step("9999-12-31T23:59:59Z", None) > 0);
    }

    #[test]
    fn wrong_arguments_are_refused() {
        let from = "2026-12-01T00:00:00Z";
        let to = "2026-12-02T00:00:00Z";
        for bad in [
            json!({}),
            json!({"from": from}),
            json!({"from": to, "to": from}),
            json!({"from": from, "to": from}),
            json!({"from": "yesterday", "to": to}),
            json!({"from": 0, "to": to}),
            json!({"from": from, "to": to, "step": 59}),
            json!({"from": from, "to": to, "step": -60}),
            json!({"from": from, "to": to, "step": "60"}),
            json!({"from": from, "to": to, "step": 60.5}),
            json!({"from": from, "to": to, "other": 1}),
        ] {
            let error = period(bad.clone()).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidRequest, "{bad}");
        }
    }

    #[test]
    fn means_are_weighted_and_gaps_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let record = |time, cpu: f64, mem, samples| Record {
            time,
            cpu_mean: cpu,
            cpu_max: cpu * 2.0,
            mem_mean: mem,
            mem_max: mem * 2,
            samples,
        };
        for record in [
            // Before the period, then two minutes of the first step, across midnight.
            record(START - 180, 50.0, 1, 6),
            record(START - 60, 10.0, 100, 1),
            record(START, 30.0, 500, 3),
            // The third step; the second has nothing.
            record(START + 240, 1.0, 7, 6),
            // At `to`: out.
            record(START + 360, 50.0, 1, 6),
        ] {
            store::append(dir.path(), &record).unwrap();
        }
        let period = Period {
            from: Timestamp::from_unix(START - 60).unwrap(),
            to: Timestamp::from_unix(START + 360).unwrap(),
            step: 120,
        };
        let points = gather(dir.path(), &period).unwrap();
        assert_eq!(
            points,
            [
                HistoryPoint {
                    time: "2026-12-21T23:59:00Z".into(),
                    cpu_percent_mean: 25.0,
                    cpu_percent_max: 60.0,
                    mem_used_bytes_mean: 400,
                    mem_used_bytes_max: 1000,
                },
                HistoryPoint {
                    time: "2026-12-22T00:03:00Z".into(),
                    cpu_percent_mean: 1.0,
                    cpu_percent_max: 2.0,
                    mem_used_bytes_mean: 7,
                    mem_used_bytes_max: 14,
                },
            ]
        );
        assert!(gather(&dir.path().join("none"), &period)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn the_command_line_gives_the_arguments_of_a_request() {
        let args = from_cli(&["--from", "a", "--to", "b", "--step", "300"]).unwrap();
        assert_eq!(Value::Object(args), json!({"from":"a","to":"b","step":300}));
        for bad in [
            &["--from"][..],
            &["--step", "x"],
            &["--from", "a", "--from", "b"],
            &["a"],
        ] {
            assert!(from_cli(bad).is_err(), "{bad:?}");
        }
    }
}
