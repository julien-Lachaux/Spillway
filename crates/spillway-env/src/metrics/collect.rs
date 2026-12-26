//! The collector, `spillway-env metrics collect`: a sample every 10 seconds, one line per
//! minute. The minute being sampled is lost when it stops.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use spillway_common::envelope::{ContractError, ErrorCode};

use super::store::{self, Record};
use crate::linux::{self, Cpu};
use crate::machine::{test_seam, Machine};
use crate::settings::{self, Settings};

const INTERVAL: Duration = Duration::from_secs(10);

/// Samples of the current minute.
struct Minute {
    time: i64,
    cpu_sum: f64,
    cpu_max: f64,
    mem_sum: u128,
    mem_max: u64,
    samples: u32,
}

impl Minute {
    fn record(&self) -> Record {
        let cpu_mean = self.cpu_sum / f64::from(self.samples);
        Record {
            time: self.time,
            cpu_mean: cpu_mean.min(self.cpu_max),
            cpu_max: self.cpu_max,
            mem_mean: u64::try_from(self.mem_sum / u128::from(self.samples))
                .unwrap_or(self.mem_max),
            mem_max: self.mem_max,
            samples: self.samples,
        }
    }
}

struct Collector<'a> {
    machine: &'a Machine,
    dir: PathBuf,
    /// The CPU counters of the previous sample: the use is measured between two.
    previous: Option<Cpu>,
    minute: Option<Minute>,
    pruned: Option<i64>,
}

impl<'a> Collector<'a> {
    fn new(machine: &'a Machine, dir: PathBuf) -> Self {
        Self {
            machine,
            dir,
            previous: None,
            minute: None,
            pruned: None,
        }
    }

    /// Take one sample at `now`, seconds since the epoch. The first only reads the counters.
    fn tick(&mut self, now: i64) -> Result<(), String> {
        let cpu = linux::cpu(self.machine)?;
        let memory = linux::memory(self.machine)?;
        let percent = self.previous.as_ref().map(|b| linux::cpu_percent(b, &cpu));
        self.previous = Some(cpu);
        let Some(percent) = percent else {
            return Ok(());
        };
        let time = now - now.rem_euclid(60);
        // Another minute, later or (the clock went back) earlier: the current one is complete.
        let written = if self.minute.as_ref().is_some_and(|m| m.time != time) {
            self.flush()
        } else {
            Ok(())
        };
        let minute = self.minute.get_or_insert(Minute {
            time,
            cpu_sum: 0.0,
            cpu_max: 0.0,
            mem_sum: 0,
            mem_max: 0,
            samples: 0,
        });
        minute.cpu_sum += percent;
        minute.cpu_max = minute.cpu_max.max(percent);
        minute.mem_sum += u128::from(memory.used);
        minute.mem_max = minute.mem_max.max(memory.used);
        minute.samples += 1;
        written
    }

    /// Write the current minute, and after the first one of a day remove the old files.
    fn flush(&mut self) -> Result<(), String> {
        let Some(minute) = self.minute.take() else {
            return Ok(());
        };
        store::append(&self.dir, &minute.record())
            .map_err(|e| format!("cannot write the metrics: {e}"))?;
        self.prune(store::day_of(minute.time))
    }

    /// Once a day, with the retention of the settings as they are then.
    fn prune(&mut self, today: i64) -> Result<(), String> {
        if self.pruned == Some(today) {
            return Ok(());
        }
        let retention = Settings::load(self.machine).count(settings::METRICS_RETENTION_DAYS);
        store::prune(&self.dir, today, retention)
            .map_err(|e| format!("cannot prune the metrics: {e}"))?;
        self.pruned = Some(today);
        Ok(())
    }
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// Runs until it is stopped. A failed sample is reported once, and tried again.
pub fn run(machine: &Machine) -> Result<(), ContractError> {
    let dir = super::dir(machine).ok_or_else(|| {
        ContractError::new(
            ErrorCode::Internal,
            "the home folder of the account is not known",
        )
    })?;
    let mut collector = Collector::new(machine, dir);
    // Tests only: that many samples without waiting, then the current minute and stop.
    let mut left: Option<u32> = test_seam("SPILLWAY_TEST_SAMPLES").and_then(|n| n.parse().ok());
    let mut failure = None;
    loop {
        let result = collector.tick(now());
        if let Err(why) = &result {
            if failure.as_ref() != Some(why) {
                crate::log(why);
            }
        }
        failure = result.err();
        match &mut left {
            None => std::thread::sleep(INTERVAL),
            Some(0) => return collector.flush().map_err(internal),
            Some(n) => *n -= 1,
        }
    }
}

fn internal(why: String) -> ContractError {
    ContractError::new(ErrorCode::Internal, why)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    /// 2026-12-22T00:00:00Z.
    const START: i64 = 1_797_897_600;

    fn machine(root: &Path) -> Machine {
        Machine {
            root: root.into(),
            home: Some(root.join("home")),
            programs: None,
            uid: Some(1000),
            session: None,
        }
    }

    /// Counters after `busy` and `idle` ticks, and `used` KiB of memory.
    fn proc(root: &Path, busy: u64, idle: u64, used: u64) {
        fs::create_dir_all(root.join("proc")).unwrap();
        let stat = format!("cpu  {busy} 0 0 {idle} 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0\n");
        fs::write(root.join("proc/stat"), stat).unwrap();
        let free = 1000 - used;
        let meminfo = format!("MemTotal: 1000 kB\nMemAvailable: {free} kB\n");
        fs::write(root.join("proc/meminfo"), meminfo).unwrap();
    }

    fn records(dir: &Path) -> Vec<Record> {
        let days = store::days(dir).unwrap();
        let read = |(day, path): &(i64, PathBuf)| store::read(path, *day).unwrap();
        days.iter().flat_map(read).collect()
    }

    #[test]
    fn a_minute_is_written_with_its_mean_and_maximum_when_it_ends() {
        let root = tempfile::tempdir().unwrap();
        let machine = machine(root.path());
        let dir = root.path().join("metrics");
        let mut collector = Collector::new(&machine, dir.clone());
        for (at, busy, idle, used) in [
            (0, 0, 0, 100),
            (10, 20, 80, 100),
            (20, 80, 120, 300),
            (60, 90, 210, 500),
        ] {
            proc(root.path(), busy, idle, used);
            collector.tick(START + at).unwrap();
            if at < 60 {
                assert!(records(&dir).is_empty());
            }
        }
        assert_eq!(
            records(&dir),
            [Record {
                time: START,
                cpu_mean: 40.0,
                cpu_max: 60.0,
                mem_mean: 200 * 1024,
                mem_max: 300 * 1024,
                samples: 2,
            }]
        );
    }

    #[test]
    fn a_clock_jump_ends_the_minute_and_a_failed_sample_is_a_gap() {
        let root = tempfile::tempdir().unwrap();
        let machine = machine(root.path());
        let dir = root.path().join("metrics");
        let mut collector = Collector::new(&machine, dir.clone());
        proc(root.path(), 0, 0, 1);
        collector.tick(START + 600).unwrap();
        collector.tick(START + 610).unwrap();
        // Back ten minutes, then a day ahead.
        collector.tick(START + 20).unwrap();
        collector.tick(START + 86_400).unwrap();
        fs::remove_file(root.path().join("proc/stat")).unwrap();
        assert!(collector.tick(START + 86_460).is_err());
        collector.flush().unwrap();
        let mut times: Vec<_> = records(&dir).iter().map(|r| r.time - START).collect();
        times.sort_unstable();
        assert_eq!(times, [0, 600, 86_400]);
    }

    #[test]
    fn the_retention_of_the_settings_is_applied() {
        let root = tempfile::tempdir().unwrap();
        let machine = machine(root.path());
        let file = root.path().join("home/.config/spillway/environment.conf");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "SPILLWAY_METRICS_RETENTION_DAYS=1\n").unwrap();
        let dir = root.path().join("metrics");
        for days in [5, 1] {
            let record = Record {
                time: START - days * 86_400,
                cpu_mean: 0.0,
                cpu_max: 0.0,
                mem_mean: 0,
                mem_max: 0,
                samples: 1,
            };
            store::append(&dir, &record).unwrap();
        }
        proc(root.path(), 0, 0, 1);
        let mut collector = Collector::new(&machine, dir.clone());
        collector.tick(START).unwrap();
        collector.tick(START + 10).unwrap();
        collector.flush().unwrap();
        let days: Vec<_> = records(&dir).iter().map(|r| r.time - START).collect();
        assert_eq!(days, [-86_400, 0]);
    }
}
