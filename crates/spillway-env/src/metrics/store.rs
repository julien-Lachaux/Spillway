//! The day files: `<dir>/YYYY-MM-DD` (UTC), one line per minute of numbers only:
//! `<minute> <cpu mean> <cpu max> <memory mean> <memory max> <samples>`.
//!
//! Their content is untrusted: read with a bound, and a line that is not exactly this is left
//! out. So is a last line without its line ending, which a stopped write leaves.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use spillway_engine::Timestamp;

use crate::machine::read_bounded;

pub const DAY: i64 = 86_400;
/// A full day is about 70 KiB; more only after the clock went back again and again.
const MAX_FILE_BYTES: u64 = 1 << 20;
const MAX_LINE_BYTES: usize = 128;
/// Far above the 6 samples of a minute, and small enough to add up without overflow.
const MAX_SAMPLES: u32 = 1000;

/// One minute. `cpu` is a percentage, `mem` bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Record {
    /// Start of the minute, seconds since the epoch.
    pub time: i64,
    pub cpu_mean: f64,
    pub cpu_max: f64,
    pub mem_mean: u64,
    pub mem_max: u64,
    /// The weight of the means.
    pub samples: u32,
}

impl Record {
    fn line(&self) -> String {
        format!(
            "{} {:.1} {:.1} {} {} {}\n",
            self.time, self.cpu_mean, self.cpu_max, self.mem_mean, self.mem_max, self.samples
        )
    }

    fn parse(line: &str) -> Option<Self> {
        if line.len() > MAX_LINE_BYTES {
            return None;
        }
        let mut fields = line.split(' ');
        let record = Self {
            time: fields.next()?.parse().ok()?,
            cpu_mean: fields.next()?.parse().ok()?,
            cpu_max: fields.next()?.parse().ok()?,
            mem_mean: fields.next()?.parse().ok()?,
            mem_max: fields.next()?.parse().ok()?,
            samples: fields.next()?.parse().ok()?,
        };
        let percent = |v: f64| (0.0..=100.0).contains(&v);
        let valid = fields.next().is_none()
            && Timestamp::from_unix(record.time).is_some()
            && percent(record.cpu_mean)
            && percent(record.cpu_max)
            && record.cpu_mean <= record.cpu_max
            && record.mem_mean <= record.mem_max
            && (1..=MAX_SAMPLES).contains(&record.samples);
        valid.then_some(record)
    }
}

/// The number of the day (days since the epoch) of an instant.
pub fn day_of(time: i64) -> i64 {
    time.div_euclid(DAY)
}

fn file_name(day: i64) -> Option<String> {
    let text = Timestamp::from_unix(day.checked_mul(DAY)?)?.to_string();
    Some(text.get(..10)?.to_string())
}

fn day_of_name(name: &str) -> Option<i64> {
    if name.len() != 10 {
        return None;
    }
    let start = Timestamp::parse(&format!("{name}T00:00:00Z"))?;
    Some(day_of(start.unix_seconds()))
}

/// The day files of the folder, oldest first. Other names are not ours.
pub fn days(dir: &Path) -> io::Result<Vec<(i64, PathBuf)>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut days = Vec::new();
    for entry in entries {
        let entry = entry?;
        if let Some(day) = entry.file_name().to_str().and_then(day_of_name) {
            days.push((day, entry.path()));
        }
    }
    days.sort();
    Ok(days)
}

/// The valid records of one day file.
pub fn read(path: &Path, day: i64) -> io::Result<Vec<Record>> {
    let bytes = read_bounded(path, MAX_FILE_BYTES)?;
    let records = bytes
        .split_inclusive(|b| *b == b'\n')
        .filter_map(|line| line.strip_suffix(b"\n"))
        .filter_map(|line| Record::parse(std::str::from_utf8(line).ok()?))
        // A record of another day does not belong here.
        .filter(|record| day_of(record.time) == day);
    Ok(records.collect())
}

/// Add one record to the file of its day, readable by the account only.
pub fn append(dir: &Path, record: &Record) -> io::Result<()> {
    let name = file_name(day_of(record.time))
        .ok_or_else(|| io::Error::other("the clock of the environment is wrong"))?;
    create_dir(dir)?;
    let path = dir.join(name);
    // Before opening: opening a named pipe would block.
    match fs::symlink_metadata(&path) {
        Ok(found) if !found.is_file() => return Err(io::Error::other("not a regular file")),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut file = open(&path)?;
    let mut text = record.line();
    if !ends_a_line(&mut file)? {
        // Close what a stopped write left, so that it does not spoil this record.
        text.insert(0, '\n');
    }
    file.write_all(text.as_bytes())
}

fn ends_a_line(file: &mut File) -> io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0];
    file.read_exact(&mut last)?;
    Ok(last == *b"\n")
}

fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(file)
}

fn create_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Remove the files older than `retention` days.
///
/// Called once today's file exists. Days are counted from the file before it, not from the clock
/// alone: after the clock jumped far ahead, the one file written there does not take the whole
/// history with it. After days without collection, the old files stay one more day.
pub fn prune(dir: &Path, today: i64, retention: u32) -> io::Result<()> {
    let days = days(dir)?;
    let Some((anchor, _)) = days.iter().rev().filter(|(day, _)| *day <= today).nth(1) else {
        return Ok(());
    };
    let oldest_kept = anchor + 1 - i64::from(retention);
    for (_, path) in days.iter().filter(|(day, _)| *day < oldest_kept) {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-22T00:00:00Z.
    const TODAY: i64 = 20_809;

    fn record(time: i64) -> Record {
        Record {
            time,
            cpu_mean: 12.5,
            cpu_max: 40.0,
            mem_mean: 100,
            mem_max: 200,
            samples: 6,
        }
    }

    #[test]
    fn a_record_is_read_as_written_in_a_private_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a/metrics");
        let at = TODAY * DAY + 60;
        append(&folder, &record(at)).unwrap();
        append(&folder, &record(at + 60)).unwrap();
        let file = folder.join("2026-12-22");
        assert_eq!(read(&file, TODAY).unwrap(), [record(at), record(at + 60)]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&folder), mode(&file)), (0o700, 0o600));
        }
    }

    #[test]
    fn wrong_and_partial_lines_are_left_out_and_repaired() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("2026-12-22");
        let at = TODAY * DAY;
        let good = record(at).line();
        let bad = [
            "",
            "text",
            "1 2 3",
            &format!("{at} NaN 1 1 1 1"),
            &format!("{at} 1 101 1 1 1"),
            &format!("{at} 2 1 1 1 1"),
            &format!("{at} 1 1 2 1 1"),
            &format!("{at} 1 1 1 1 0"),
            &format!("{at} 1 1 1 1 4294967295"),
            &format!("{at} 1 1 1 1 1 1"),
            "-60 1 1 1 1 1",
            // Another day.
            "60 1 1 1 1 1",
        ]
        .join("\n");
        let mut bytes = format!("{bad}\n\u{0}\n").into_bytes();
        bytes.extend_from_slice(b"\xff\xfe\n");
        bytes.extend_from_slice(good.as_bytes());
        bytes.extend_from_slice(format!("{at} 1.0 1.0 1").as_bytes());
        fs::write(&file, bytes).unwrap();
        assert_eq!(read(&file, TODAY).unwrap(), [record(at)]);

        append(dir.path(), &record(at + 60)).unwrap();
        assert_eq!(read(&file, TODAY).unwrap(), [record(at), record(at + 60)]);
    }

    #[test]
    fn a_file_too_large_and_a_folder_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("2026-12-22");
        fs::write(&file, vec![b'\n'; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(read(&file, TODAY).is_err());
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(append(dir.path(), &record(TODAY * DAY)).is_err());
    }

    fn files(dir: &Path) -> Vec<i64> {
        days(dir).unwrap().iter().map(|(d, _)| d - TODAY).collect()
    }

    fn with(offsets: &[i64]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for offset in offsets {
            append(dir.path(), &record((TODAY + offset) * DAY)).unwrap();
        }
        dir
    }

    #[test]
    fn files_beyond_the_retention_are_removed_and_others_kept() {
        let dir = with(&[-40, -31, -30, -1, 0]);
        fs::write(dir.path().join("notes"), "x").unwrap();
        prune(dir.path(), TODAY, 30).unwrap();
        assert_eq!(files(dir.path()), [-30, -1, 0]);
        assert!(dir.path().join("notes").exists());
        prune(dir.path(), TODAY, 1).unwrap();
        assert_eq!(files(dir.path()), [-1, 0]);
    }

    #[test]
    fn a_clock_jump_does_not_erase_the_history() {
        // The clock jumped ten years ahead, then came back.
        let dir = with(&[-2, -1, 0, 3650]);
        prune(dir.path(), TODAY + 3650, 30).unwrap();
        assert_eq!(files(dir.path()), [-2, -1, 0, 3650]);
        prune(dir.path(), TODAY, 30).unwrap();
        assert_eq!(files(dir.path()), [-2, -1, 0, 3650]);
    }
}
