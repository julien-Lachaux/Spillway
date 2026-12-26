//! The journal of `spillway-env` calls: one JSON line per call, written when it ends. Apart from
//! the attempt journal. The caller decides what goes in `target` and `args`: nothing secret.
//!
//! The file and its lock are mode 600, in a folder of the writing account; a link or anything but
//! a regular file at their place is refused. At [`MAX_BYTES`] the file is moved aside, and only
//! one such archive is kept.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Map, Value};

/// Size from which the journal is rotated.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// A writer holds the lock for one line: waiting longer means someone holds it on purpose.
const LOCK_WAIT: Duration = Duration::from_secs(2);

#[derive(Debug, Serialize)]
pub struct Call {
    pub v: u8,
    /// When the call started, UTC.
    pub at: String,
    pub actor: String,
    pub command: String,
    /// The workspace (slug) or the project concerned.
    pub target: Option<String>,
    pub args: Map<String, Value>,
    /// `ok`, or the error code of the refusal or failure.
    pub code: String,
    pub duration_ms: u64,
}

/// `2026-12-23T10:15:30.007Z`.
pub fn now() -> String {
    let now = jiff::Timestamp::now();
    format!(
        "{}.{:03}Z",
        now.strftime("%Y-%m-%dT%H:%M:%S"),
        now.subsec_millisecond()
    )
}

/// `<path><suffix>`, next to the journal.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn refused(why: &str) -> io::Error {
    io::Error::other(why.to_string())
}

/// The folder of the journal, made if absent with `mode`. It must be a real folder of the
/// writing account: root must never write where another account can redirect it.
fn folder(path: &Path, mode: u32) -> io::Result<()> {
    let Some(folder) = path.parent() else {
        return Err(refused("the journal has no folder"));
    };
    let existed = fs::symlink_metadata(folder).is_ok();
    if !existed {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, mode);
        builder.create(folder)?;
        // Whatever the umask of the caller.
        #[cfg(unix)]
        fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(mode))?;
    }
    let meta = fs::symlink_metadata(folder)?;
    if !meta.is_dir() {
        return Err(refused("the folder of the journal is not a folder"));
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::uid(&meta) != rustix::process::geteuid().as_raw() {
        return Err(refused(
            "the folder of the journal belongs to another account",
        ));
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

/// Open or create a regular file of mode 600, without following a link or waiting on a pipe.
fn open(path: &Path) -> io::Result<File> {
    if fs::symlink_metadata(path).is_ok_and(|m| !m.is_file()) {
        return Err(refused("the journal is not a regular file"));
    }
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(refused("the journal is not a regular file"));
    }
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(file)
}

fn lock(file: &File) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(fs::TryLockError::WouldBlock) => return Err(refused("the journal stays locked")),
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Append one line. `folder_mode` is for a folder that does not exist yet.
pub fn append(path: &Path, call: &Call, folder_mode: u32) -> io::Result<()> {
    folder(path, folder_mode)?;
    let mut line = serde_json::to_string(call)?;
    line.push('\n');
    // A lock of its own: the journal itself is renamed by the rotation.
    let guard = open(&beside(path, ".lock"))?;
    lock(&guard)?;
    let mut file = open(path)?;
    let length = file.metadata()?.len();
    if length > 0 && length + line.len() as u64 > MAX_BYTES {
        fs::rename(path, beside(path, ".1"))?;
        file = open(path)?;
    } else if length > 0 {
        // The last write was cut: this line must not be glued to it.
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            line.insert(0, '\n');
        }
    }
    file.write_all(line.as_bytes())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn call(command: &str) -> Call {
        Call {
            v: 1,
            at: now(),
            actor: "operator".into(),
            command: command.into(),
            target: None,
            args: Map::new(),
            code: "ok".into(),
            duration_ms: 3,
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn lines_are_appended_in_a_private_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/calls.jsonl");
        append(&path, &call("a.b"), 0o700).unwrap();
        append(&path, &call("c.d"), 0o700).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        let mut keys: Vec<_> = lines[0].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "actor",
                "args",
                "at",
                "code",
                "command",
                "duration_ms",
                "target",
                "v"
            ]
        );
        assert_eq!(lines[1]["command"], "c.d");
        assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
    }

    #[test]
    fn a_cut_line_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calls.jsonl");
        fs::write(&path, "{\"v\":1,").unwrap();
        append(&path, &call("a.b"), 0o700).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 2);
    }

    #[test]
    fn one_archive_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calls.jsonl");
        let archive = dir.path().join("calls.jsonl.1");
        for mark in *b"ab" {
            fs::write(&path, vec![mark; MAX_BYTES as usize]).unwrap();
            append(&path, &call("a.b"), 0o700).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 1);
            assert_eq!(fs::read(&archive).unwrap()[0], mark);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn links_and_other_things_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        fs::write(&victim, "kept").unwrap();
        for name in ["calls.jsonl", "calls.jsonl.lock"] {
            let at = dir.path().join(name);
            // The lock of an earlier round is a real file.
            let _ = fs::remove_file(&at);
            symlink(&victim, &at).unwrap();
            assert!(append(&dir.path().join("calls.jsonl"), &call("a.b"), 0o700).is_err());
            fs::remove_file(&at).unwrap();
        }
        fs::create_dir(dir.path().join("calls.jsonl")).unwrap();
        assert!(append(&dir.path().join("calls.jsonl"), &call("a.b"), 0o700).is_err());
        let real = dir.path().join("real");
        fs::create_dir(&real).unwrap();
        symlink(&real, dir.path().join("linked")).unwrap();
        assert!(append(&dir.path().join("linked/calls.jsonl"), &call("a.b"), 0o700).is_err());
        assert_eq!(fs::read_dir(&real).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(&victim).unwrap(), "kept");
    }

    #[test]
    fn a_held_lock_does_not_block_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calls.jsonl");
        let held = open(&beside(&path, ".lock")).unwrap();
        held.lock().unwrap();
        assert!(append(&path, &call("a.b"), 0o700).is_err());
    }
}
