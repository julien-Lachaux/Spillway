//! The lock file `.spillway/lock.toml`: the pinned version, the checksums of its binaries and the
//! fingerprints of the managed files. Written by the machine only.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::fingerprint::is_sha256;
use crate::output::Problem;
use crate::paths::{self, LOCK};

/// The lock format this version writes, and the newest it reads.
pub const FORMAT: i64 = 1;

/// Largest lock file read.
pub const MAX_BYTES: u64 = 1024 * 1024;

const BANNER: &str = "# Written by spillway-project. Do not edit by hand.\n";

/// What the launcher needs from a lock. FROZEN CONTRACT: `lock_format` and `version` are readable
/// in every format, by every version of the binary; never rename or move them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub version: Version,
    /// SHA-256 of the release binary, by target triple.
    pub checksums: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    AgentInstructions,
    AgentDefinition,
    ClaudeConfig,
    Hook,
    Schema,
    BriefPrompt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedFile {
    pub path: String,
    pub sha256: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lock {
    pub header: Header,
    /// Sorted by path.
    pub managed_files: Vec<ManagedFile>,
}

fn invalid(message: impl Into<String>) -> Problem {
    Problem::error("lock_invalid", LOCK, message)
        .fix("Restore the lock from Git: it is never edited by hand.")
}

fn syntax_error(text: &str, e: &toml::de::Error) -> Problem {
    let mut p = invalid(format!("not a valid lock: {}.", e.message()));
    p.line = e
        .span()
        .and_then(|s| text.get(..s.start))
        .and_then(|before| u32::try_from(before.matches('\n').count() + 1).ok());
    p
}

/// An exact version: `x.y.z` or `x.y.z-pre`. Never a range, never `latest`.
pub fn exact_version(s: &str) -> Option<Version> {
    Version::parse(s).ok().filter(|v| v.build.is_empty())
}

fn is_target(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

impl Header {
    /// Read the part the launcher uses. The managed files are not looked at: another version may
    /// record things this one does not know.
    pub fn parse(text: &str) -> Result<Self, Problem> {
        let doc: toml::Table = text.parse().map_err(|e| syntax_error(text, &e))?;
        let format = doc
            .get("lock_format")
            .and_then(toml::Value::as_integer)
            .filter(|f| *f >= 1)
            .ok_or_else(|| invalid("'lock_format' must be a positive integer."))?;
        let version = doc
            .get("version")
            .and_then(toml::Value::as_str)
            .and_then(exact_version)
            .ok_or_else(|| invalid("'version' must be an exact version such as \"0.4.0\"."))?;
        if format > FORMAT {
            return Err(Problem::error(
                "lock_format_unsupported",
                LOCK,
                format!(
                    "lock format {format} (Spillway {version}) is newer than this \
                     spillway-project can read ({FORMAT})."
                ),
            )
            .fix("Install a newer spillway-project on this machine."));
        }
        let table = doc
            .get("checksums")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| invalid("the table 'checksums' is missing."))?;
        let mut checksums = BTreeMap::new();
        for (target, sum) in table {
            let sum = sum.as_str().filter(|s| is_sha256(s) && is_target(target));
            let sum = sum.ok_or_else(|| {
                invalid(format!(
                    "'checksums.{target}' must be the SHA-256 of the binary for a target."
                ))
            })?;
            checksums.insert(target.clone(), sum.to_string());
        }
        Ok(Self { version, checksums })
    }
}

impl Lock {
    pub fn parse(text: &str) -> Result<Self, Problem> {
        #[derive(Deserialize)]
        struct Files {
            #[serde(default)]
            managed_files: Vec<ManagedFile>,
        }
        let header = Header::parse(text)?;
        let files: Files = toml::from_str(text).map_err(|e| syntax_error(text, &e))?;
        let mut managed_files = files.managed_files;
        let mut seen = HashSet::new();
        for f in &managed_files {
            paths::check_managed(&f.path)
                .map_err(|why| invalid(format!("managed file path '{}' {why}.", f.path)))?;
            if !is_sha256(&f.sha256) {
                return Err(invalid(format!(
                    "the sha256 of managed file '{}' is not a SHA-256.",
                    f.path
                )));
            }
            // Two paths that differ only by case are one file on some systems.
            if !seen.insert(f.path.to_lowercase()) {
                return Err(invalid(format!(
                    "managed file '{}' is listed twice (upper and lower case count as the same).",
                    f.path
                )));
            }
        }
        managed_files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            header,
            managed_files,
        })
    }

    /// The bytes of the lock: the same lock always gives the same ones.
    #[cfg_attr(not(test), allow(dead_code))] // Its callers are init, sync and upgrade.
    pub fn to_toml(&self) -> String {
        #[derive(Serialize)]
        struct Doc<'a> {
            lock_format: i64,
            version: String,
            checksums: &'a BTreeMap<String, String>,
            managed_files: Vec<&'a ManagedFile>,
        }
        let mut managed_files: Vec<_> = self.managed_files.iter().collect();
        managed_files.sort_by(|a, b| a.path.cmp(&b.path));
        let doc = Doc {
            lock_format: FORMAT,
            version: self.header.version.to_string(),
            checksums: &self.header.checksums,
            managed_files,
        };
        let body = toml::to_string(&doc).expect("a lock only holds strings and integers");
        format!("{BANNER}{body}")
    }

    /// Write the lock of the project at `root`: whole or not at all, and only if it changes.
    /// Returns whether the file changed.
    #[cfg_attr(not(test), allow(dead_code))] // Its callers are init, sync and upgrade.
    pub fn write(&self, root: &Path) -> Result<bool, Problem> {
        let text = self.to_toml();
        Self::parse(&text)?;
        let io = |e: io::Error| Problem::io(LOCK, format!("cannot write the lock: {e}."));
        let file = root.join(LOCK);
        let dir = file.parent().expect("the lock is in a folder");
        match fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(Problem::io(LOCK, "'.spillway' is not a real folder.")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(dir).map_err(io)?,
            Err(e) => return Err(io(e)),
        }
        let regular = fs::symlink_metadata(&file).is_ok_and(|m| m.is_file());
        if regular && fs::read(&file).is_ok_and(|old| old == text.as_bytes()) {
            return Ok(false);
        }
        let tmp = dir.join(format!(".lock.toml.{}.tmp", std::process::id()));
        let written = (|| {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, &file)
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(io(e));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Lock {
        let file = |path: &str, kind| ManagedFile {
            path: path.into(),
            sha256: "b".repeat(64),
            kind,
        };
        Lock {
            header: Header {
                version: Version::new(0, 4, 0),
                checksums: BTreeMap::from([
                    ("x86_64-unknown-linux-gnu".into(), "a".repeat(64)),
                    ("aarch64-apple-darwin".into(), "c".repeat(64)),
                ]),
            },
            managed_files: vec![
                file(".claude/agents/a.md", Kind::AgentDefinition),
                file(".spillway/hooks/pre-push", Kind::Hook),
            ],
        }
    }

    fn code(text: &str) -> String {
        Lock::parse(text).unwrap_err().code
    }

    #[test]
    fn round_trip_is_deterministic_and_sorted() {
        let lock = sample();
        let text = lock.to_toml();
        assert!(text.starts_with(BANNER));
        assert_eq!(Lock::parse(&text).unwrap(), lock);
        let mut shuffled = lock.clone();
        shuffled.managed_files.reverse();
        assert_eq!(shuffled.to_toml(), text);
    }

    #[test]
    fn the_written_form_is_stable() {
        let expected = format!(
            "{BANNER}lock_format = 1\nversion = \"0.4.0\"\n\n[checksums]\n\
             aarch64-apple-darwin = \"{c}\"\nx86_64-unknown-linux-gnu = \"{a}\"\n\n\
             [[managed_files]]\npath = \".claude/agents/a.md\"\nsha256 = \"{b}\"\n\
             kind = \"agent-definition\"\n\n\
             [[managed_files]]\npath = \".spillway/hooks/pre-push\"\nsha256 = \"{b}\"\n\
             kind = \"hook\"\n",
            a = "a".repeat(64),
            b = "b".repeat(64),
            c = "c".repeat(64),
        );
        assert_eq!(sample().to_toml(), expected);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let text = sample()
            .to_toml()
            .replace("lock_format = 1", "lock_format = 1\nfuture = true");
        assert_eq!(Lock::parse(&text).unwrap(), sample());
    }

    #[test]
    fn missing_or_wrong_fields_are_refused() {
        let good = sample().to_toml();
        for (from, to) in [
            ("lock_format = 1", ""),
            ("lock_format = 1", "lock_format = 0"),
            ("lock_format = 1", "lock_format = \"1\""),
            ("version = \"0.4.0\"", ""),
            ("version = \"0.4.0\"", "version = \"latest\""),
            ("version = \"0.4.0\"", "version = \"^0.4\""),
            ("version = \"0.4.0\"", "version = \"0.4.0+build\""),
            ("version = \"0.4.0\"", "version = \"../../x\""),
            ("[checksums]", "[other]"),
            ("aarch64-apple-darwin", "\"../x\""),
            ("kind = \"hook\"", "kind = \"lint\""),
            ("kind = \"hook\"", ""),
            (".spillway/hooks/pre-push", "../outside"),
            (".spillway/hooks/pre-push", ".CLAUDE/agents/A.md"),
            (&"a".repeat(64), "abc"),
            (&"b".repeat(64), "abc"),
        ] {
            let text = good.replace(from, to);
            assert_ne!(text, good, "{from}");
            assert_eq!(code(&text), "lock_invalid", "{from} -> {to}");
        }
    }

    #[test]
    fn a_syntax_error_gives_its_line() {
        let p = Lock::parse("lock_format = 1\n<<<<<<< HEAD\n").unwrap_err();
        assert_eq!((p.code.as_str(), p.line), ("lock_invalid", Some(2)));
    }

    #[test]
    fn a_newer_format_is_refused_by_name_using_the_frozen_fields_only() {
        let p = Header::parse("lock_format = 2\nversion = \"9.0.0\"\nchecksums = 3\n").unwrap_err();
        assert_eq!(p.code, "lock_format_unsupported");
        assert!(p.message.contains("9.0.0"), "{}", p.message);
    }

    #[test]
    fn the_header_does_not_judge_what_another_version_records() {
        let text = sample().to_toml().replace("\"hook\"", "\"future-kind\"");
        assert_eq!(Header::parse(&text).unwrap(), sample().header);
        assert_eq!(code(&text), "lock_invalid");
    }

    #[test]
    fn write_replaces_the_file_and_skips_a_no_op() {
        let dir = tempfile::tempdir().unwrap();
        let mut lock = sample();
        assert!(lock.write(dir.path()).unwrap());
        assert!(!lock.write(dir.path()).unwrap());
        lock.header.version = Version::new(0, 5, 0);
        assert!(lock.write(dir.path()).unwrap());
        let text = fs::read_to_string(dir.path().join(LOCK)).unwrap();
        assert_eq!(Lock::parse(&text).unwrap(), lock);
        let left = fs::read_dir(dir.path().join(".spillway")).unwrap().count();
        assert_eq!(left, 1, "no temporary file left");
    }

    #[test]
    fn write_refuses_a_lock_it_could_not_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut lock = sample();
        lock.managed_files[0].path = "../x".into();
        assert_eq!(lock.write(dir.path()).unwrap_err().code, "lock_invalid");
        assert!(!dir.path().join(LOCK).exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_does_not_follow_a_symlink_out_of_the_project() {
        let outside = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".spillway")).unwrap();
        assert_eq!(sample().write(dir.path()).unwrap_err().code, "io_error");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
