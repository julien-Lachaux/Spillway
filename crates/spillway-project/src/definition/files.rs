//! What the semantic checks may ask about the project's files. No process is started: whether a
//! file is tracked is read from the Git index directly.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    /// The file exists and Git tracks it.
    Tracked,
    /// The file exists and Git does not track it.
    Untracked,
    /// No such file in the repository.
    Missing,
    /// The file exists; whether Git tracks it could not be determined.
    Unknown,
}

/// The files of a project: its working tree, or the tree of a commit.
///
/// Paths are relative to the repository root, with `/` separators and no `..` segment.
pub trait ProjectFiles {
    fn status(&self, path: &str) -> FileStatus;
    /// At most `limit` bytes from the start of a file, or `None` if it cannot be read.
    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>>;
}

/// The working tree of a project.
pub struct DiskFiles {
    root: PathBuf,
    /// Paths in the Git index; `None` when there is no repository or its index is not understood.
    tracked: Option<HashSet<Vec<u8>>>,
}

impl DiskFiles {
    pub fn new(root: &Path) -> Self {
        DiskFiles {
            root: root.to_path_buf(),
            tracked: tracked_files(root),
        }
    }

    /// The real path of a regular file, unless a symbolic link leads out of the project.
    fn locate(&self, path: &str) -> Option<PathBuf> {
        let root = self.root.canonicalize().ok()?;
        let file = root.join(path).canonicalize().ok()?;
        (file.starts_with(&root) && file.is_file()).then_some(file)
    }
}

impl ProjectFiles for DiskFiles {
    fn status(&self, path: &str) -> FileStatus {
        if self.locate(path).is_none() {
            return FileStatus::Missing;
        }
        match &self.tracked {
            None => FileStatus::Unknown,
            Some(tracked) if tracked.contains(path.as_bytes()) => FileStatus::Tracked,
            Some(_) => FileStatus::Untracked,
        }
    }

    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        std::fs::File::open(self.locate(path)?)
            .ok()?
            .take(limit as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    }
}

/// An index larger than this is not read: 256 MiB is over a million files.
const MAX_INDEX_BYTES: u64 = 256 * 1024 * 1024;

fn tracked_files(root: &Path) -> Option<HashSet<Vec<u8>>> {
    let git = root.join(".git");
    let directory = if git.is_dir() {
        git
    } else {
        // In a worktree, `.git` is a file naming the real directory.
        let text = std::fs::read_to_string(&git).ok()?;
        root.join(text.strip_prefix("gitdir:")?.trim())
    };
    let index = directory.join("index");
    match index.metadata() {
        Ok(data) if data.len() <= MAX_INDEX_BYTES => {}
        // A new repository has no index until the first `git add`.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && directory.join("HEAD").is_file() => {
            return Some(HashSet::new())
        }
        _ => return None,
    }
    let bytes = std::fs::read(index).ok()?;
    // Object names are 20 bytes (SHA-1) or 32 (SHA-256); only the right size parses to the end.
    parse_index(&bytes, 20).or_else(|| parse_index(&bytes, 32))
}

/// Paths of a Git index, versions 2 to 4. `None` for anything unexpected, including a split or
/// sparse index, whose list of files is not complete.
pub(super) fn parse_index(bytes: &[u8], hash: usize) -> Option<HashSet<Vec<u8>>> {
    let number = |at: usize| -> Option<u32> {
        Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    let version = number(4)?;
    if bytes.get(..4)? != b"DIRC" || !(2..=4).contains(&version) {
        return None;
    }
    let mut paths = HashSet::new();
    let mut previous: Vec<u8> = Vec::new();
    let mut at = 12;
    for _ in 0..number(8)? {
        let start = at;
        let mode = number(start + 24)?;
        at = start + 40 + hash;
        let flags = u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?);
        at += 2;
        if flags & 0x4000 != 0 {
            at += 2; // Extended flags.
        }
        let mut name = Vec::new();
        if version == 4 {
            // The name shares a prefix with the previous one, minus this many last bytes.
            let mut byte = *bytes.get(at)?;
            at += 1;
            let mut dropped = usize::from(byte & 0x7f);
            while byte & 0x80 != 0 {
                byte = *bytes.get(at)?;
                at += 1;
                dropped = dropped
                    .checked_add(1)?
                    .checked_mul(128)?
                    .checked_add(usize::from(byte & 0x7f))?;
            }
            name.extend_from_slice(&previous[..previous.len().checked_sub(dropped)?]);
        }
        let length = bytes.get(at..)?.iter().position(|&b| b == 0)?;
        name.extend_from_slice(&bytes[at..at + length]);
        at += length;
        at = if version == 4 {
            at + 1
        } else {
            // Entries are padded with 1 to 8 NUL bytes to a multiple of 8.
            start + (at - start + 8) / 8 * 8
        };
        let recorded = usize::from(flags & 0x0fff);
        if name.is_empty() || recorded != name.len().min(0x0fff) {
            return None;
        }
        // Regular files and symbolic links; not submodules.
        if matches!(mode >> 12, 0o10 | 0o12) {
            paths.insert(name.clone());
        }
        previous = name;
    }
    while at + hash < bytes.len() {
        if matches!(bytes.get(at..at + 4)?, b"link" | b"sdir") {
            return None;
        }
        at = at
            .checked_add(8)?
            .checked_add(usize::try_from(number(at + 4)?).ok()?)?;
    }
    (at + hash == bytes.len()).then_some(paths)
}
