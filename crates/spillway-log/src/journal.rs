//! The journal file: append-only JSONL, one `write` per event under an exclusive lock, mode 600.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::event::Event;

/// The events of the journal, and the lines that could not be read (number, reason).
#[derive(Debug, Default)]
pub struct Content {
    pub events: Vec<(usize, Event)>,
    pub skipped: Vec<(usize, String)>,
}

fn parse(bytes: &[u8]) -> Content {
    let mut content = Content::default();
    for (index, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match Event::from_line(line) {
            Ok(event) => content.events.push((index + 1, event)),
            Err(why) => content.skipped.push((index + 1, why)),
        }
    }
    content
}

/// `~/.local/state/spillway/attempts.jsonl`.
pub fn default_path() -> Result<PathBuf, String> {
    ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|home| home.is_absolute())
        .map(|home| home.join(".local/state/spillway/attempts.jsonl"))
        .ok_or_else(|| "the home folder cannot be found (HOME)".to_string())
}

/// A link or a pipe in place of the journal would send the events elsewhere, or block.
fn refuse_unusual(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => Err(io::Error::other("the journal is not a regular file")),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Read without creating anything: a machine with no journal has no attempt.
pub fn read(path: &Path) -> io::Result<Content> {
    refuse_unusual(path)?;
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Content::default()),
        Err(e) => return Err(e),
    };
    // Never half of a line being written.
    file.lock_shared()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(parse(&bytes))
}

/// The journal opened for one write; the lock is released when it is dropped.
pub struct Journal {
    file: File,
    pub content: Content,
    /// The last write was cut: the next event must start on its own line.
    cut: bool,
}

impl Journal {
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(folder)?;
        }
        refuse_unusual(path)?;
        let mut options = OpenOptions::new();
        options.read(true).append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        file.lock()?;
        #[cfg(unix)]
        file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Self {
            content: parse(&bytes),
            cut: bytes.last().is_some_and(|b| *b != b'\n'),
            file,
        })
    }

    /// Validate, then append in one `write` and sync.
    pub fn append(&mut self, event: &Event) -> Result<(), String> {
        event.validate()?;
        let mut line = event.to_line().map_err(|e| e.to_string())?;
        if self.cut {
            line.insert(0, '\n');
        }
        self.file
            .write_all(line.as_bytes())
            .and_then(|()| self.file.sync_data())
            .map_err(|e| format!("cannot write the journal: {e}"))?;
        self.cut = false;
        Ok(())
    }
}

const ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// UTC time to the millisecond, then 6 random characters: sortable, and unique across machines.
pub fn new_id(now: jiff::Timestamp) -> Result<String, String> {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|e| format!("no random source: {e}"))?;
    let mut n = u64::from_le_bytes(random);
    let mut id = format!(
        "{}{:03}Z-",
        now.strftime("%Y%m%dT%H%M%S"),
        now.subsec_millisecond()
    );
    for _ in 0..6 {
        id.push(char::from(ALPHABET[(n % 36) as usize]));
        n /= 36;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields;

    #[test]
    fn ids_are_sortable_by_time_and_differ() {
        let early: jiff::Timestamp = "2026-12-22T10:15:30.007Z".parse().unwrap();
        let late: jiff::Timestamp = "2026-12-22T10:15:30.120Z".parse().unwrap();
        let (a, b) = (new_id(early).unwrap(), new_id(late).unwrap());
        assert!(a.starts_with("20261222T101530007Z-"), "{a}");
        assert_eq!(a.len(), 26);
        assert!(a < b);
        assert!(fields::id(&a).is_ok());
        assert_ne!(new_id(early).unwrap(), new_id(early).unwrap());
    }
}
