//! Where `check` reads the project from: the working tree, or one commit (`--rev`).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use spillway_project::definition::FileStatus;

use crate::git;
use crate::output::Problem;
use crate::validator;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Missing,
    /// Something else than a regular file reached through real folders.
    NotAFile,
    /// Larger than the limit given by the caller.
    TooLarge,
    File(Vec<u8>),
}

pub trait Tree {
    /// Read the file at `path` (relative, `/` separators, already checked), up to `max` bytes.
    fn read(&self, path: &str, max: u64) -> Result<Entry, Problem>;
    /// How messages name this tree: "the working tree", "commit 1234abcd".
    fn name(&self) -> String;
    /// Problems of the project definition, at the final level.
    fn definition(&self) -> Vec<Problem>;
    /// Warnings about the clone that holds this tree; none for a commit.
    fn clone_warnings(&self) -> Vec<Problem> {
        Vec::new()
    }
}

/// Whether no file has this name: absent, or a name that Windows forbids (such as `*`).
fn cannot_exist(e: &io::Error) -> bool {
    const ERROR_INVALID_NAME: i32 = 123;
    e.kind() == io::ErrorKind::NotFound
        || (cfg!(windows) && e.raw_os_error() == Some(ERROR_INVALID_NAME))
}

pub struct WorkTree {
    pub root: PathBuf,
}

impl Tree for WorkTree {
    fn read(&self, path: &str, max: u64) -> Result<Entry, Problem> {
        let io = |e: io::Error| Problem::io(path, format!("cannot read the file: {e}."));
        let mut file = self.root.clone();
        let mut parts = path.split('/').peekable();
        // Look at every folder on the way: a symbolic link could lead out of the project.
        while let Some(part) = parts.next() {
            file.push(part);
            let meta = match fs::symlink_metadata(&file) {
                Ok(m) => m,
                Err(e) if cannot_exist(&e) => return Ok(Entry::Missing),
                Err(e) => return Err(io(e)),
            };
            let last = parts.peek().is_none();
            if (last && !meta.is_file()) || (!last && !meta.is_dir()) {
                return Ok(Entry::NotAFile);
            }
        }
        let mut content = Vec::new();
        File::open(&file)
            .and_then(|f| f.take(max.saturating_add(1)).read_to_end(&mut content))
            .map_err(io)?;
        if content.len() as u64 > max {
            return Ok(Entry::TooLarge);
        }
        Ok(Entry::File(content))
    }

    fn name(&self) -> String {
        "the working tree".into()
    }

    fn definition(&self) -> Vec<Problem> {
        validator::work_tree(self)
    }

    /// Git runs no hook, and says nothing, when `core.hooksPath` names nothing: a moved clone.
    fn clone_warnings(&self) -> Vec<Problem> {
        let Ok(Some(value)) = git::hooks_path(&self.root) else {
            return Vec::new();
        };
        match fs::metadata(self.root.join(&value)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => vec![Problem::warning(
                "hooks_path_missing",
                "",
                format!(
                    "core.hooksPath names '{}', which does not exist: Git runs no hook in this \
                     clone.",
                    value.display()
                ),
            )
            .fix("Run 'spillway-project sync', or correct core.hooksPath.")],
            _ => Vec::new(),
        }
    }
}

pub struct CommitTree {
    root: PathBuf,
    commit: String,
}

impl CommitTree {
    pub fn new(root: &Path, rev: &str) -> Result<Self, Problem> {
        Ok(Self {
            root: root.to_path_buf(),
            commit: git::commit_id(root, rev)?,
        })
    }

    /// Whether the commit holds the file at `path`. As in the working tree, a symbolic link
    /// counts when it leads to a file of the project, and only its own path is tracked.
    pub fn status(&self, path: &str) -> Result<FileStatus, Problem> {
        // The schema refuses these paths; no program can be started with a NUL in an argument.
        if path.contains(char::is_control) {
            return Ok(FileStatus::Missing);
        }
        let entry = git::tree_entry(&self.root, &self.commit, path)?;
        let link = match &entry {
            Some((mode, _)) if mode.starts_with("100") => return Ok(FileStatus::Tracked),
            Some((mode, _)) => mode == "120000",
            None => false,
        };
        let there = git::linked_file(&self.root, &self.commit, path)?.is_some();
        Ok(match (there, link) {
            (false, _) => FileStatus::Missing,
            (true, true) => FileStatus::Tracked,
            (true, false) => FileStatus::Untracked,
        })
    }

    /// At most `limit` bytes from the start of a file that `status` found.
    pub fn read_linked(&self, path: &str, limit: usize) -> Result<Vec<u8>, Problem> {
        match git::linked_file(&self.root, &self.commit, path)? {
            Some(id) => git::blob_start(&self.root, &id, limit),
            None => Err(Problem::io(
                path,
                format!("cannot read this file of {}.", self.name()),
            )),
        }
    }
}

impl Tree for CommitTree {
    fn read(&self, path: &str, max: u64) -> Result<Entry, Problem> {
        // As in the working tree, every parent must be a real folder: a link could lead anywhere.
        for (end, _) in path.match_indices('/') {
            match git::tree_entry(&self.root, &self.commit, &path[..end])? {
                None => return Ok(Entry::Missing),
                Some((mode, _)) if mode != "040000" => return Ok(Entry::NotAFile),
                Some(_) => {}
            }
        }
        let Some((mode, id)) = git::tree_entry(&self.root, &self.commit, path)? else {
            return Ok(Entry::Missing);
        };
        if !mode.starts_with("100") {
            return Ok(Entry::NotAFile);
        }
        if git::blob_size(&self.root, &id)? > max {
            return Ok(Entry::TooLarge);
        }
        git::blob(&self.root, &id).map(Entry::File)
    }

    fn name(&self) -> String {
        format!("commit {}", self.commit.get(..12).unwrap_or(&self.commit))
    }

    fn definition(&self) -> Vec<Problem> {
        validator::commit(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .status()
            .unwrap();
        assert!(ok.success(), "{args:?}");
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("d")).unwrap();
        fs::write(dir.path().join("d/f"), "committed").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("f", dir.path().join("d/link")).unwrap();
            std::os::unix::fs::symlink("d", dir.path().join("linkdir")).unwrap();
        }
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["add", "-A"]);
        git(dir.path(), &["commit", "-q", "-m", "c"]);
        dir
    }

    fn both(dir: &Path) -> [Box<dyn Tree>; 2] {
        [
            Box::new(WorkTree {
                root: dir.to_path_buf(),
            }),
            Box::new(CommitTree::new(dir, "HEAD").unwrap()),
        ]
    }

    #[test]
    fn both_trees_read_alike() {
        let dir = repo();
        for t in both(dir.path()) {
            let read = |p, max| t.read(p, max).unwrap();
            assert_eq!(read("d/f", 9), Entry::File(b"committed".to_vec()));
            assert_eq!(read("d/f", 8), Entry::TooLarge);
            assert_eq!(read("d/none", 9), Entry::Missing);
            assert_eq!(read("none/f", 9), Entry::Missing);
            assert_eq!(read("d", 9), Entry::NotAFile);
            assert_eq!(read("*", 9), Entry::Missing, "no pattern matching");
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_followed() {
        let dir = repo();
        let [work, commit] = both(dir.path());
        assert_eq!(work.read("d/link", 9).unwrap(), Entry::NotAFile);
        assert_eq!(commit.read("d/link", 9).unwrap(), Entry::NotAFile);
        assert_eq!(work.read("linkdir/f", 9).unwrap(), Entry::NotAFile);
        assert_eq!(commit.read("linkdir/f", 9).unwrap(), Entry::NotAFile);
        assert_eq!(
            commit.read("d/f/x", 9).unwrap(),
            work.read("d/f/x", 9).unwrap()
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_files_of_a_commit_have_the_status_they_have_on_disk() {
        use spillway_project::definition::{DiskFiles, ProjectFiles};
        use std::os::unix::fs::symlink;
        let dir = repo();
        let outside = tempfile::NamedTempFile::new().unwrap();
        symlink(outside.path(), dir.path().join("out")).unwrap();
        symlink("none", dir.path().join("dangling")).unwrap();
        symlink("loop", dir.path().join("loop")).unwrap();
        fs::write(dir.path().join("with space"), "x").unwrap();
        git(dir.path(), &["add", "-A"]);
        git(dir.path(), &["commit", "-q", "-m", "links"]);
        let disk = DiskFiles::new(dir.path());
        let commit = CommitTree::new(dir.path(), "HEAD").unwrap();
        for (path, expected) in [
            ("d/f", FileStatus::Tracked),
            ("d/link", FileStatus::Tracked),
            ("with space", FileStatus::Tracked),
            ("linkdir/f", FileStatus::Untracked),
            ("d", FileStatus::Missing),
            ("linkdir", FileStatus::Missing),
            ("out", FileStatus::Missing),
            ("dangling", FileStatus::Missing),
            ("loop", FileStatus::Missing),
            ("none", FileStatus::Missing),
            ("d/f/x", FileStatus::Missing),
            ("*", FileStatus::Missing),
            ("x blob y", FileStatus::Missing),
            ("d/f\nd/f", FileStatus::Missing),
            ("d/f\0", FileStatus::Missing),
        ] {
            assert_eq!(commit.status(path).unwrap(), expected, "{path:?}");
            assert_eq!(disk.status(path), expected, "{path:?} on disk");
        }
        assert_eq!(commit.read_linked("d/link", 99).unwrap(), b"committed");
        assert_eq!(commit.read_linked("linkdir/f", 4).unwrap(), b"comm");
        assert_eq!(commit.read_linked("none", 4).unwrap_err().code, "io_error");
    }

    #[test]
    fn the_start_of_a_large_file_is_enough() {
        let dir = repo();
        fs::write(dir.path().join("large"), vec![b'x'; 4 << 20]).unwrap();
        git(dir.path(), &["add", "-A"]);
        git(dir.path(), &["commit", "-q", "-m", "large"]);
        let commit = CommitTree::new(dir.path(), "HEAD").unwrap();
        assert_eq!(commit.read_linked("large", 100).unwrap(), [b'x'; 100]);
    }

    #[test]
    fn a_commit_ignores_the_working_tree() {
        let dir = repo();
        fs::write(dir.path().join("d/f"), "changed").unwrap();
        let [work, commit] = both(dir.path());
        assert_eq!(
            work.read("d/f", 99).unwrap(),
            Entry::File(b"changed".to_vec())
        );
        assert_eq!(
            commit.read("d/f", 99).unwrap(),
            Entry::File(b"committed".to_vec())
        );
    }

    #[test]
    fn an_unknown_commit_is_a_usage_error_or_a_missing_object() {
        let dir = repo();
        let code = |rev: &str| CommitTree::new(dir.path(), rev).err().unwrap().code;
        assert_eq!(code("no-such-branch"), "invalid_usage");
        assert_eq!(code("--all"), "invalid_usage");
        assert_eq!(code(&"1".repeat(40)), "io_error");
    }
}
