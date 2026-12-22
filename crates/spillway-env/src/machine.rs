//! Where things are on this machine, and as whom the program runs.
//!
//! Debug builds read `SPILLWAY_TEST_*` variables so that the end-to-end tests never touch the
//! real machine. Release builds do not: a caller must not be able to replace the root-owned
//! settings by its own.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Where programs are looked for. Never in the caller's `PATH`.
pub const SEARCH_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

#[derive(Debug, Clone)]
pub struct Machine {
    /// `/`, except in tests.
    pub root: PathBuf,
    /// The account's home folder, when known.
    pub home: Option<PathBuf>,
    /// Tests only: the folder holding every external program.
    pub programs: Option<PathBuf>,
    /// Effective user id; `None` where the notion does not exist.
    pub uid: Option<u32>,
    /// The folder a command line was run from; `None` for `rpc`, which has no session.
    pub session: Option<PathBuf>,
}

impl Machine {
    pub fn current() -> Self {
        Self {
            root: test_seam("SPILLWAY_TEST_ROOT").map_or_else(|| "/".into(), PathBuf::from),
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|h| h.is_absolute()),
            programs: test_seam("SPILLWAY_TEST_PROGRAMS").map(PathBuf::from),
            uid: match test_seam("SPILLWAY_TEST_UID") {
                Some(uid) => uid.parse().ok(),
                None => effective_uid(),
            },
            session: None,
        }
    }

    pub fn is_root(&self) -> bool {
        self.uid == Some(0)
    }

    /// A path given from `/`, without its leading slash.
    pub fn path(&self, from_root: &str) -> PathBuf {
        self.root.join(from_root)
    }

    pub fn in_home(&self, relative: &str) -> Option<PathBuf> {
        Some(self.home.as_ref()?.join(relative))
    }

    /// A program of the system, by name.
    pub fn program(&self, name: &str) -> Option<PathBuf> {
        match &self.programs {
            Some(dir) => Some(dir.join(name)),
            None => SEARCH_PATH
                .split(':')
                .map(|dir| Path::new(dir).join(name))
                .find(|p| p.is_file()),
        }
    }
}

#[cfg(debug_assertions)]
pub fn test_seam(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(not(debug_assertions))]
pub fn test_seam(_name: &str) -> Option<String> {
    None
}

#[cfg(unix)]
fn effective_uid() -> Option<u32> {
    Some(rustix::process::geteuid().as_raw())
}

#[cfg(not(unix))]
fn effective_uid() -> Option<u32> {
    None
}

/// Read a regular file of at most `max` bytes; anything else (folder, pipe, device, larger file)
/// is an error.
pub fn read_bounded(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    // Before opening: opening a named pipe would block.
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::other(format!("larger than {max} bytes")));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_are_bounded_and_limited_to_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "12345").unwrap();
        assert_eq!(read_bounded(&file, 5).unwrap(), b"12345");
        assert!(read_bounded(&file, 4).is_err());
        assert!(read_bounded(dir.path(), 5).is_err());
        assert_eq!(
            read_bounded(&dir.path().join("none"), 5)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        #[cfg(unix)]
        assert!(read_bounded(Path::new("/dev/zero"), 5).is_err());
    }
}
