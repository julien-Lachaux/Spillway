//! The stored state of the workspaces (`~/.local/state/spillway/`) and the locks around it.
//!
//! One `workspaces/<slug>.workspace` file each, as JSON; its format is private. A file that is
//! not of this format was written by the Bash `spillway-env`: it is not taken over, but its
//! slug stays reserved, it counts toward the limit and nothing it owns is touched.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::workspace::{
    ApplicableLimits, LimitWarning, StartStep, WorkspaceError, WorkspaceState,
};
use spillway_engine::WorkspaceNames;

use crate::machine::read_bounded;

const FORMAT: u32 = 1;
const EXTENSION: &str = "workspace";
/// The name is part of the agreement with the `repo.*` commands.
const REPOSITORIES_LOCK: &str = "repos.lock";
const MAX_STATE_BYTES: u64 = 1 << 20;
/// A reader holds a workspace lock for an instant; `up` and `down` for minutes.
const WORKSPACE_LOCK_WAIT: Duration = Duration::from_millis(500);
/// The environment lock covers a few reads and writes, or a cleanup.
const ENVIRONMENT_LOCK_WAIT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub format: u32,
    pub slug: String,
    pub project: String,
    pub branch: String,
    pub worktree: PathBuf,
    pub url: Option<String>,
    pub state: WorkspaceState,
    /// Of the last `up`, until it ends well.
    #[serde(default)]
    pub step: Option<StartStep>,
    pub error: Option<WorkspaceError>,
    #[serde(default)]
    pub warnings: Vec<LimitWarning>,
    /// Applicable to the containers of the last `up`.
    #[serde(default)]
    pub limits: Option<ApplicableLimits>,
    /// Kept for the environment file of the project, by label, until the workspace is removed.
    #[serde(default)]
    pub ports: BTreeMap<String, u16>,
    /// Last lines of the last project command that failed.
    #[serde(default)]
    pub hook_output: Vec<String>,
    pub created_at: String,
    pub created_by: String,
}

impl Record {
    pub fn new(slug: &str, project: &str, branch: &str, worktree: PathBuf) -> Self {
        Self {
            format: FORMAT,
            slug: slug.into(),
            project: project.into(),
            branch: branch.into(),
            worktree,
            url: None,
            state: WorkspaceState::Starting,
            step: None,
            error: None,
            warnings: Vec::new(),
            limits: None,
            ports: BTreeMap::new(),
            hook_output: Vec::new(),
            created_at: String::new(),
            created_by: String::new(),
        }
    }

    pub fn fail(&mut self, error: &ContractError) {
        self.state = WorkspaceState::Failed;
        self.error = Some(WorkspaceError {
            code: error.code.as_str().into(),
            message: error.message.clone(),
        });
    }
}

/// A state file of the Bash tool: only what protects its objects is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreign {
    pub slug: String,
    pub worktree: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Stored {
    /// Sorted by slug.
    pub records: Vec<Record>,
    pub foreign: Vec<Foreign>,
}

impl Stored {
    pub fn count(&self) -> usize {
        self.records.len() + self.foreign.len()
    }

    /// Every slug known on the environment.
    pub fn slugs(&self) -> impl Iterator<Item = &str> {
        let records = self.records.iter().map(|r| r.slug.as_str());
        records.chain(self.foreign.iter().map(|f| f.slug.as_str()))
    }

    /// The slug of the workspace whose worktree this is.
    pub fn owner_of(&self, worktree: &Path) -> Option<&str> {
        let same = |other: &Path| canonical(other) == canonical(worktree);
        let record = self.records.iter().find(|r| same(&r.worktree));
        record.map(|r| r.slug.as_str()).or_else(|| {
            let foreign = self.foreign.iter();
            foreign
                .filter(|f| f.worktree.as_deref().is_some_and(same))
                .map(|f| f.slug.as_str())
                .next()
        })
    }
}

/// The path without links, or as it is when it does not exist.
pub fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Released when dropped.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

pub struct Store {
    dir: PathBuf,
}

fn internal(what: &str, error: io::Error) -> ContractError {
    ContractError::new(ErrorCode::Internal, format!("{what}: {error}"))
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn states(&self) -> PathBuf {
        self.dir.join("workspaces")
    }

    /// The caller has checked that `slug` is a workspace slug.
    fn file(&self, slug: &str) -> PathBuf {
        self.states().join(format!("{slug}.{EXTENSION}"))
    }

    pub fn load_all(&self) -> Result<Stored, ContractError> {
        let mut stored = Stored::default();
        let entries = match fs::read_dir(self.states()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(stored),
            Err(e) => return Err(internal("cannot list the stored workspaces", e)),
        };
        for entry in entries {
            let path = entry
                .map_err(|e| internal("cannot list the stored workspaces", e))?
                .path();
            if path.extension().is_none_or(|e| e != EXTENSION) {
                continue;
            }
            let Some(slug) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            match read(&path, slug) {
                Some(Ok(record)) => stored.records.push(record),
                Some(Err(foreign)) => stored.foreign.push(foreign),
                None => {}
            }
        }
        stored.records.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(stored)
    }

    /// `unknown_workspace` for anything this program did not create.
    pub fn load(&self, slug: &str) -> Result<Record, ContractError> {
        let unknown = |why: &str| {
            ContractError::new(ErrorCode::UnknownWorkspace, why.to_string()).detail("slug", slug)
        };
        if WorkspaceNames::new(slug).is_err() {
            return Err(ContractError::invalid("invalid workspace slug"));
        }
        match read(&self.file(slug), slug) {
            Some(Ok(record)) => Ok(record),
            Some(Err(_)) => Err(unknown(
                "this workspace was not created by this program: remove it with the tool that did",
            )),
            None => Err(unknown("no workspace has this slug")),
        }
    }

    /// Whole or not at all, readable by the account only.
    pub fn save(&self, record: &Record) -> Result<(), ContractError> {
        let file = self.file(&record.slug);
        let text = serde_json::to_vec(record)
            .map_err(|e| internal("cannot write the state", io::Error::other(e)))?;
        write_atomically(&file, &text, 0o600).map_err(|e| internal("cannot write the state", e))
    }

    pub fn delete(&self, slug: &str) -> Result<(), ContractError> {
        match fs::remove_file(self.file(slug)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(internal("cannot delete the state", e))
            }
            _ => Ok(()),
        }
    }

    /// Lock files are never deleted: two processes could then hold "the same" lock.
    fn lock_file(&self, name: &str) -> Result<File, ContractError> {
        let dir = self.dir.join("locks");
        create_private_dir(&dir).map_err(|e| internal("cannot create the lock folder", e))?;
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(name))
            .map_err(|e| internal("cannot open a lock", e))
    }

    fn lock(&self, name: &str, wait: Duration) -> Result<Lock, ContractError> {
        acquire(self.lock_file(name)?, wait, File::try_lock)
    }

    /// Shared with the other workspace commands, against `repo.remove` and `repo.move`, which
    /// hold it alone: they see a project's workspaces by their state files and worktree
    /// folders. Taken before the other locks.
    pub fn lock_repositories(&self) -> Result<Lock, ContractError> {
        create_private_dir(&self.dir).map_err(|e| internal("cannot create the state folder", e))?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(REPOSITORIES_LOCK))
            .map_err(|e| internal("cannot open a lock", e))?;
        acquire(file, ENVIRONMENT_LOCK_WAIT, File::try_lock_shared)
    }

    /// Held while the limit is checked and a slug reserved, and around any removal.
    pub fn lock_environment(&self) -> Result<Lock, ContractError> {
        self.lock("environment.lock", ENVIRONMENT_LOCK_WAIT)
    }

    /// Held for the duration of an `up` or a `down`; `busy` if someone else holds it.
    pub fn lock_workspace(&self, slug: &str) -> Result<Lock, ContractError> {
        self.lock(&format!("{slug}.lock"), WORKSPACE_LOCK_WAIT)
            .map_err(|e| e.detail("slug", slug))
    }

    /// The record as a reader sees it: `starting` or `removing` without a process working on it
    /// is a failure, `interrupted`.
    pub fn observed(&self, record: Record) -> Record {
        let transitional =
            |r: &Record| matches!(r.state, WorkspaceState::Starting | WorkspaceState::Removing);
        if !transitional(&record) {
            return record;
        }
        let Ok(file) = self.lock_file(&format!("{}.lock", record.slug)) else {
            return record;
        };
        // Shared: readers do not hide the death of a writer from each other.
        if file.try_lock_shared().is_err() {
            return record;
        }
        // Read again under the lock: the writer may just have finished.
        let mut record = self.load(&record.slug).unwrap_or(record);
        if transitional(&record) {
            let what = record.state.as_str();
            record.state = WorkspaceState::Failed;
            record.error = Some(WorkspaceError {
                code: ErrorCode::Interrupted.as_str().into(),
                message: format!("the process {what} this workspace stopped before the end"),
            });
        }
        record
    }
}

fn acquire(
    file: File,
    wait: Duration,
    attempt: fn(&File) -> Result<(), TryLockError>,
) -> Result<Lock, ContractError> {
    let started = Instant::now();
    loop {
        match attempt(&file) {
            Ok(()) => return Ok(Lock { _file: file }),
            Err(TryLockError::WouldBlock) if started.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(ContractError::new(
                    ErrorCode::Busy,
                    "another command is working on it: try again when it is done",
                ))
            }
            Err(TryLockError::Error(e)) => return Err(internal("cannot lock", e)),
        }
    }
}

/// `None`: no such file. `Err`: not a record of this program.
fn read(path: &Path, slug: &str) -> Option<Result<Record, Foreign>> {
    // A name that is no slug cannot own engine objects.
    WorkspaceNames::new(slug).ok()?;
    let foreign = |worktree| {
        Some(Err(Foreign {
            slug: slug.into(),
            worktree,
        }))
    };
    let bytes = match read_bounded(path, MAX_STATE_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
        Err(_) => return foreign(None),
    };
    match serde_json::from_slice::<Record>(&bytes) {
        Ok(record) if record.format == FORMAT && record.slug == slug => Some(Ok(record)),
        _ => foreign(
            String::from_utf8_lossy(&bytes)
                .lines()
                .find_map(|l| l.strip_prefix("WORKTREE="))
                .map(PathBuf::from),
        ),
    }
}

/// Folders only the account can enter.
pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Write next to the file, then rename over it: a reader sees the old or the new text, and a
/// link at the destination is replaced, not followed.
pub fn write_atomically(file: &Path, text: &[u8], mode: u32) -> io::Result<()> {
    let dir = file.parent().ok_or_else(|| io::Error::other("no folder"))?;
    create_private_dir(dir)?;
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(name);
    let _ = fs::remove_file(&temporary);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    options.open(&temporary)?.write_all(text)?;
    fs::rename(&temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state"));
        (dir, store)
    }

    fn record(slug: &str) -> Record {
        Record::new(slug, "demo", "main", "/nowhere".into())
    }

    #[test]
    fn records_are_saved_read_and_deleted() {
        let (_dir, store) = store();
        assert_eq!(store.load_all().unwrap().count(), 0);
        store.save(&record("demo-b")).unwrap();
        store.save(&record("demo-a")).unwrap();
        let all = store.load_all().unwrap();
        assert_eq!(all.slugs().collect::<Vec<_>>(), ["demo-a", "demo-b"]);
        assert_eq!(store.load("demo-a").unwrap(), record("demo-a"));
        store.delete("demo-a").unwrap();
        store.delete("demo-a").unwrap();
        let error = store.load("demo-a").unwrap_err();
        assert_eq!(error.code, ErrorCode::UnknownWorkspace);
    }

    #[test]
    fn a_slug_cannot_leave_the_state_folder() {
        let (_dir, store) = store();
        for slug in ["", "..", "../x", "a/b", "A"] {
            let error = store.load(slug).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidRequest, "{slug}");
        }
    }

    #[test]
    fn a_state_of_the_bash_tool_is_reserved_not_taken_over() {
        let (_dir, store) = store();
        let file = store.file("fix-login");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "REPO=/r\nBRANCH=fix/login\nWORKTREE=/w/fix-login\n").unwrap();
        let all = store.load_all().unwrap();
        assert_eq!((all.records.len(), all.count()), (0, 1));
        assert_eq!(all.owner_of(Path::new("/w/fix-login")), Some("fix-login"));
        let error = store.load("fix-login").unwrap_err();
        assert_eq!(error.code, ErrorCode::UnknownWorkspace);
    }

    #[test]
    fn a_record_without_a_start_step_is_still_read() {
        let mut old = serde_json::to_value(record("demo")).unwrap();
        old.as_object_mut().unwrap().remove("step");
        let old: Record = serde_json::from_value(old).unwrap();
        assert_eq!(old.step, None);
    }

    #[test]
    fn workspaces_share_the_repository_lock_against_an_exclusive_holder() {
        let (_dir, store) = store();
        let one = store.lock_repositories().unwrap();
        let two = store.lock_repositories().unwrap();
        let other = File::open(store.dir.join("repos.lock")).unwrap();
        assert!(other.try_lock().is_err());
        drop((one, two));
        assert!(other.try_lock().is_ok());
    }

    #[test]
    fn a_workspace_lock_is_exclusive_and_tells_interrupted_states() {
        let (_dir, store) = store();
        store.save(&record("demo")).unwrap();
        let lock = store.lock_workspace("demo").unwrap();
        assert_eq!(
            store.lock_workspace("demo").unwrap_err().code,
            ErrorCode::Busy
        );
        let seen = store.observed(record("demo"));
        assert_eq!(seen.state, WorkspaceState::Starting);
        drop(lock);
        let seen = store.observed(record("demo"));
        assert_eq!(seen.state, WorkspaceState::Failed);
        // Where it stopped is kept.
        assert_eq!(seen.step, record("demo").step);
        assert_eq!(seen.error.unwrap().code, "interrupted");
        // Reading writes nothing.
        assert_eq!(store.load("demo").unwrap().state, WorkspaceState::Starting);
    }
}
