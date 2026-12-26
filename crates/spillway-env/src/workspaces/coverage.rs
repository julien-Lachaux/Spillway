//! The files of the worktree that the approval of a command covers besides its argv: those the
//! argv names, and those the project lists in `workspace.reads`. Changing one asks for a new
//! approval (operator decision, 2026-12-26).
//!
//! Spillway does not know what a tool reads by itself (a compose file, a makefile): the project
//! says it. The files are hashed right before the command runs, not locked: a process of the same
//! account can still change one in between.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path};

use serde::Serialize;
use sha2::{Digest, Sha256};
use spillway_common::envelope::{ContractError, ErrorCode};

use super::project;
use crate::machine::read_untrusted;

const MAX_FILES: usize = 1000;
const MAX_FILE_BYTES: u64 = 32 << 20;
const MAX_TOTAL_BYTES: u64 = 128 << 20;
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CoveredFile {
    /// From the worktree.
    pub path: String,
    /// `None`: listed by the project, and not there.
    pub sha256: Option<String>,
}

struct Found<'a> {
    worktree: &'a Path,
    files: BTreeMap<String, Option<String>>,
    bytes: u64,
}

fn refused(path: &str, why: &str) -> ContractError {
    ContractError::new(
        ErrorCode::HookFailed,
        format!("{path}: {why}: the approval of the command cannot cover it"),
    )
    .detail("path", path)
}

/// `argv` as it is run from `worktree`; `reads`: files and folders the project lists.
pub fn files(
    worktree: &Path,
    argv: &[String],
    reads: &[String],
) -> Result<Vec<CoveredFile>, ContractError> {
    let mut found = Found {
        worktree,
        files: BTreeMap::new(),
        bytes: 0,
    };
    for (at, argument) in argv.iter().enumerate() {
        // A program without `/` is looked up in the system folders, never in the worktree.
        if at == 0 && !argument.contains('/') {
            continue;
        }
        found.argument(argument)?;
        if let Some((_, value)) = argument.split_once('=') {
            found.argument(value)?;
        }
    }
    for path in reads {
        found.listed(path, 0)?;
    }
    Ok(found
        .files
        .into_iter()
        .map(|(path, sha256)| CoveredFile { path, sha256 })
        .collect())
}

impl Found<'_> {
    /// An argument that is the path of a file of the worktree. One that says it leads elsewhere
    /// (absolute, or with `..`) is left to who reads the argv; a link that hides it is refused.
    fn argument(&mut self, argument: &str) -> Result<(), ContractError> {
        let path = Path::new(argument);
        let full = self.worktree.join(path);
        // Also false for text that is no path at all.
        if argument.is_empty() || !fs::metadata(&full).is_ok_and(|m| m.is_file()) {
            return Ok(());
        }
        let shown_outside = path.components().any(|c| c == Component::ParentDir)
            || !full.starts_with(self.worktree);
        if shown_outside && project::inside(self.worktree, argument).is_none() {
            return Ok(());
        }
        self.file(argument)
    }

    /// A file, or a folder and everything in it.
    fn listed(&mut self, path: &str, depth: usize) -> Result<(), ContractError> {
        let full = self.worktree.join(path);
        let Ok(kind) = fs::symlink_metadata(&full).map(|m| m.file_type()) else {
            return self.add(path, None);
        };
        if !kind.is_dir() {
            return self.file(path);
        }
        if depth == MAX_DEPTH {
            return Err(refused(path, "too many nested folders"));
        }
        // The folder itself may be reached through a link.
        if project::inside(self.worktree, path).is_none() {
            return Err(refused(path, "leads outside the worktree"));
        }
        let entries = fs::read_dir(&full)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(|e| refused(path, &format!("cannot be read ({e})")))?;
        if entries.is_empty() {
            return self.add(path, None);
        }
        for entry in entries {
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| refused(path, "holds a name that is not UTF-8"))?;
            self.listed(&format!("{path}/{name}"), depth + 1)?;
        }
        Ok(())
    }

    fn file(&mut self, path: &str) -> Result<(), ContractError> {
        if self.files.contains_key(path) {
            return Ok(());
        }
        let real = project::inside(self.worktree, path)
            .ok_or_else(|| refused(path, "leads outside the worktree, or nowhere"))?;
        let bytes = read_untrusted(&real, MAX_FILE_BYTES)
            .map_err(|e| refused(path, &format!("cannot be read ({e})")))?;
        self.bytes += bytes.len() as u64;
        if self.bytes > MAX_TOTAL_BYTES {
            return Err(refused(path, "too much to read with the files before it"));
        }
        self.add(path, Some(hex(&bytes)))
    }

    fn add(&mut self, path: &str, sha256: Option<String>) -> Result<(), ContractError> {
        self.files.insert(path.to_string(), sha256);
        if self.files.len() > MAX_FILES {
            return Err(refused(path, "too many files"));
        }
        Ok(())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    fn worktree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in [
            ("run/up.sh", "up"),
            ("run/lib/a.sh", "a"),
            ("make", "x"),
            ("compose.yaml", "c"),
        ] {
            let path = dir.path().join("wt").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    fn paths(dir: &Path, argv: &[&str], reads: &[&str]) -> Vec<String> {
        files(&dir.join("wt"), &list(argv), &list(reads))
            .unwrap()
            .into_iter()
            .map(|f| f.path + if f.sha256.is_some() { "" } else { " (none)" })
            .collect()
    }

    #[test]
    fn the_files_an_argv_names_are_covered() {
        let dir = worktree();
        let own = dir.path().join("wt/run/up.sh");
        let own = own.to_str().unwrap();
        for (argv, expected) in [
            (&["run/up.sh", "-x"][..], &["run/up.sh"][..]),
            (&["sh", "run/up.sh"], &["run/up.sh"]),
            (&["tool", "--file=compose.yaml"], &["compose.yaml"]),
            (&["sh", own], &[own]),
            // The program of the system, not the file of that name; a folder; no file.
            (&["make", "run", "up", ""], &[]),
            (&["sh", "/etc/passwd"], &[]),
        ] {
            assert_eq!(paths(dir.path(), argv, &[]), expected, "{argv:?}");
        }
    }

    #[test]
    fn listed_files_and_folders_are_covered_and_a_missing_one_is_said() {
        let dir = worktree();
        let reads = ["run", "compose.yaml", "gone"];
        assert_eq!(
            paths(dir.path(), &["make", "up"], &reads),
            ["compose.yaml", "gone (none)", "run/lib/a.sh", "run/up.sh"]
        );
    }

    #[test]
    fn a_changed_content_changes_the_hash() {
        let dir = worktree();
        let of = || files(&dir.path().join("wt"), &list(&["sh", "run/up.sh"]), &[]).unwrap();
        let before = of();
        fs::write(dir.path().join("wt/run/up.sh"), "other").unwrap();
        assert_ne!(of(), before);
    }

    #[test]
    fn a_link_out_of_the_worktree_is_refused() {
        let dir = worktree();
        let wt = dir.path().join("wt");
        fs::write(dir.path().join("evil.sh"), "x").unwrap();
        symlink(dir.path().join("evil.sh"), wt.join("run/out.sh")).unwrap();
        symlink("up.sh", wt.join("run/in.sh")).unwrap();
        assert_eq!(paths(dir.path(), &["run/in.sh"], &[]), ["run/in.sh"]);
        for (argv, reads) in [
            (&["sh", "run/out.sh"][..], &[][..]),
            (&["true"], &["run/out.sh"]),
            (&["true"], &["run"]),
        ] {
            let error = files(&wt, &list(argv), &list(reads)).unwrap_err();
            assert_eq!(error.code, ErrorCode::HookFailed);
            assert!(error.message.contains("run/out.sh"), "{error}");
        }
        // Said in the argv itself: the operator reads it.
        assert_eq!(
            paths(dir.path(), &["sh", "../evil.sh"], &[]),
            [""; 0] as [&str; 0]
        );
        // A folder reached through a link, which the walk would not follow.
        symlink(wt.join("run/lib"), wt.join("linked")).unwrap();
        assert!(files(&wt, &list(&["true"]), &list(&["linked"])).is_err());
    }
}
