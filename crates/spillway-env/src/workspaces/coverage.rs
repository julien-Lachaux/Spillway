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

pub use spillway_common::approval::CoveredFile;
use spillway_common::approval::{hex, Omitted, MAX_FILES};
use spillway_common::envelope::{ContractError, ErrorCode};

use super::project;
use crate::machine::read_untrusted;

const MAX_FILE_BYTES: u64 = 32 << 20;
const MAX_TOTAL_BYTES: u64 = 128 << 20;
const MAX_DEPTH: usize = 32;
/// Above it, a content is not something a person reads.
const MAX_SHOWN_BYTES: usize = 256 * 1024;

struct Found<'a> {
    worktree: &'a Path,
    files: BTreeMap<String, CoveredFile>,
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
    Ok(found.files.into_values().collect())
}

/// The same files with their text, read again with the hash of what is read: `room` is what may
/// still be given.
pub fn with_text(worktree: &Path, files: Vec<CoveredFile>, room: &mut usize) -> Vec<CoveredFile> {
    let read = |mut file: CoveredFile| {
        let bytes = file.sha256.as_ref().and_then(|_| {
            let real = project::inside(worktree, &file.path)?;
            read_untrusted(&real, MAX_FILE_BYTES).ok()
        });
        let Some(bytes) = bytes else {
            return file;
        };
        file.sha256 = Some(hex(&bytes));
        match String::from_utf8(bytes) {
            Ok(text) if text.contains('\0') => file.omitted = Some(Omitted::Binary),
            Ok(text) if text.len() > MAX_SHOWN_BYTES.min(*room) => {
                file.omitted = Some(Omitted::Large);
            }
            Ok(text) => {
                *room -= text.len();
                file.content = Some(text);
            }
            Err(_) => file.omitted = Some(Omitted::Binary),
        }
        file
    };
    files.into_iter().map(read).collect()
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
            return self.add(CoveredFile::new(path, None));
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
            return self.add(CoveredFile::new(path, None));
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
        self.add(CoveredFile::new(path, Some(hex(&bytes))))
    }

    fn add(&mut self, file: CoveredFile) -> Result<(), ContractError> {
        if self.files.len() == MAX_FILES {
            return Err(refused(&file.path, "too many files"));
        }
        self.files.insert(file.path.clone(), file);
        Ok(())
    }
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
    fn the_contents_are_given_while_there_is_room() {
        let dir = worktree();
        let wt = dir.path().join("wt");
        fs::write(wt.join("run/logo"), [0xff, 0]).unwrap();
        fs::write(wt.join("run/nul"), "a\0b").unwrap();
        let reads = list(&["run", "compose.yaml", "gone"]);
        let argv = list(&["true"]);
        let shown = |room: &mut usize| -> Vec<_> {
            with_text(&wt, files(&wt, &argv, &reads).unwrap(), room)
                .into_iter()
                .map(|f| (f.path, f.content, f.omitted))
                .collect()
        };
        let row = |path: &str, text: Option<&str>, omitted| {
            (path.to_string(), text.map(str::to_string), omitted)
        };
        let mut room = 3;
        assert_eq!(
            shown(&mut room),
            [
                row("compose.yaml", Some("c"), None),
                row("gone", None, None),
                row("run/lib/a.sh", Some("a"), None),
                row("run/logo", None, Some(Omitted::Binary)),
                row("run/nul", None, Some(Omitted::Binary)),
                row("run/up.sh", None, Some(Omitted::Large)),
            ]
        );
        // The same hashes, so the same fingerprint, with or without the contents.
        let bare = files(&wt, &argv, &reads).unwrap();
        let full = with_text(&wt, bare.clone(), &mut 100);
        let of = |files: &[CoveredFile]| spillway_common::approval::fingerprint(&argv, files);
        assert_eq!(of(&bare), of(&full));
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
