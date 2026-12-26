//! The state folder: private to its account, one JSON file per task, each written whole or not
//! at all. Only `serve` writes; reading never creates anything.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::activation::{Switches, Times};
use crate::error::Failure;
use crate::events;
use crate::rules::ProjectRules;
use crate::task::Task;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub environments: Vec<String>,
    pub assigned_at: String,
    /// Attempts of a task before it fails.
    #[serde(default)]
    pub max_attempts: Option<u32>,
    /// Time limit of one session.
    #[serde(default)]
    pub session_timeout_seconds: Option<u64>,
    /// Being moved to another orchestrator: nothing is scheduled.
    #[serde(default)]
    pub exported: bool,
    /// Since when the operator stopped the project here: it stays, but nothing is scheduled.
    #[serde(default)]
    pub stopped_at: Option<String>,
}

impl Project {
    /// Whether its tasks are given out and its rules start.
    pub fn is_scheduled(&self) -> bool {
        !self.exported && self.stopped_at.is_none()
    }
}

pub const DEFAULT_MAX_ATTEMPTS: u32 = 6;
pub const DEFAULT_SESSION_TIMEOUT_SECONDS: u64 = 2 * 3600;

/// Models left aside for a while after a quota or provider error, with the time it ends.
pub type Cooldowns = BTreeMap<String, String>;

pub type Projects = BTreeMap<String, Project>;

pub struct Store {
    pub root: PathBuf,
    pub switches: Switches,
}

/// `spillway/orchestrator` under `$XDG_STATE_HOME` or `$HOME/.local/state`.
pub fn default_root(var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, Failure> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|h| h.join(".local/state")))
        .map(|base| base.join("spillway/orchestrator"))
        .ok_or_else(|| Failure::new("not_configured", "cannot find the state folder: set HOME"))
}

fn cannot(what: &str, path: &Path, e: impl std::fmt::Display) -> Failure {
    Failure::runtime(format!("cannot {what} {}: {e}", path.display()))
}

/// Create `folder` if needed, and close it to other accounts. A symbolic link is refused.
fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::Error::other("it is not a real folder"));
    }
    #[cfg(unix)]
    fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// A task id is also a file name: nothing but letters, digits and `-`.
pub(crate) fn is_file_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

impl Store {
    pub fn prepare(&self) -> Result<(), Failure> {
        for folder in [
            self.root.clone(),
            self.root.join("tasks"),
            self.root.join("rules"),
        ] {
            private_folder(&folder).map_err(|e| cannot("prepare", &folder, e))?;
        }
        Ok(())
    }

    fn read<T: DeserializeOwned>(&self, path: &Path) -> Result<Option<T>, Failure> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| cannot("understand", path, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(cannot("read", path, e)),
        }
    }

    fn write(&self, path: &Path, value: &impl Serialize) -> Result<(), Failure> {
        let bytes = serde_json::to_vec(value).map_err(|e| cannot("write", path, e))?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        // A leftover of an interrupted write of this process id.
        let _ = fs::remove_file(&tmp);
        let written = (|| {
            let mut file = private_file().create_new(true).open(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&tmp, path)?;
            // So that the new name is on the disk too.
            #[cfg(unix)]
            File::open(path.parent().unwrap_or(path))?.sync_all()?;
            Ok::<_, io::Error>(())
        })();
        written.map_err(|e| {
            let _ = fs::remove_file(&tmp);
            cannot("write", path, e)
        })
    }

    pub fn projects(&self) -> Result<Projects, Failure> {
        Ok(self
            .read(&self.root.join("projects.json"))?
            .unwrap_or_default())
    }

    pub fn save_projects(&self, projects: &Projects) -> Result<(), Failure> {
        self.write(&self.root.join("projects.json"), projects)
    }

    pub fn cooldowns(&self) -> Result<Cooldowns, Failure> {
        Ok(self
            .read(&self.root.join("cooldowns.json"))?
            .unwrap_or_default())
    }

    pub fn save_cooldowns(&self, cooldowns: &Cooldowns) -> Result<(), Failure> {
        self.write(&self.root.join("cooldowns.json"), cooldowns)
    }

    /// What is known of the rules of a project, and what the operator chose. The name is one
    /// `project.assign` accepted: it has no separator.
    fn rules_file(&self, project: &str) -> PathBuf {
        self.root.join("rules").join(format!("{project}.json"))
    }

    /// With what is enabled now, whoever says it.
    pub fn rules(&self, project: &str) -> Result<ProjectRules, Failure> {
        let mut rules: ProjectRules = self.read(&self.rules_file(project))?.unwrap_or_default();
        if self.switches.by_operator_account() {
            let projects = self.projects()?;
            let since = projects.get(project).map(|p| p.assigned_at.as_str());
            let given = self.switches.enabled(project, since, &rules.turned_off);
            // Never what the file of this account says.
            (rules.enabled, rules.switches_error) = match given {
                Some(Ok(enabled)) => (enabled, None),
                Some(Err(why)) => (Times::new(), Some(why)),
                None => (Times::new(), None),
            };
        }
        Ok(rules)
    }

    pub fn save_rules(&self, project: &str, rules: &ProjectRules) -> Result<(), Failure> {
        self.write(&self.rules_file(project), rules)
    }

    pub fn remove_rules(&self, project: &str) -> Result<(), Failure> {
        let path = self.rules_file(project);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(cannot("remove", &path, e)),
            _ => Ok(()),
        }
    }

    fn task_file(&self, id: &str) -> PathBuf {
        self.root.join("tasks").join(format!("{id}.json"))
    }

    pub fn task(&self, id: &str) -> Result<Task, Failure> {
        let found = if is_file_id(id) {
            self.read(&self.task_file(id))?
        } else {
            None
        };
        found.ok_or_else(|| Failure::new("unknown_task", "there is no such task"))
    }

    /// Every task, oldest first. For what must miss none: one that cannot be read is an error.
    pub fn tasks(&self) -> Result<Vec<Task>, Failure> {
        match self.tasks_and_failure()? {
            (tasks, None) => Ok(tasks),
            (_, Some(failure)) => Err(failure),
        }
    }

    /// The tasks, and why the first one that cannot be read cannot. The ids start with the time.
    pub fn tasks_and_failure(&self) -> Result<(Vec<Task>, Option<Failure>), Failure> {
        let folder = self.root.join("tasks");
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), None)),
            Err(e) => return Err(cannot("read", &folder, e)),
        };
        let mut ids = Vec::new();
        for entry in entries {
            let name = entry.map_err(|e| cannot("read", &folder, e))?.file_name();
            if let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")) {
                if is_file_id(id) {
                    ids.push(id.to_string());
                }
            }
        }
        ids.sort();
        let mut tasks = Vec::new();
        let mut failure = None;
        for id in &ids {
            match self.task(id) {
                Ok(task) => tasks.push(task),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        Ok((tasks, failure))
    }

    /// Write a task, and the event its change is worth.
    pub fn save_task(&self, task: &Task) -> Result<(), Failure> {
        let before: Option<Task> = self.read(&self.task_file(&task.id))?;
        self.write(&self.task_file(&task.id), task)?;
        if let Some(kind) = before.and_then(|before| events::kind(&before, task)) {
            let at = jiff::Timestamp::now().to_string();
            // A lost notification does not undo the change.
            if let Err(e) = events::append(&self.root, at, kind, task) {
                eprintln!("spillway-orchestrator: cannot write an event: {e}");
            }
        }
        Ok(())
    }

    pub fn remove_task(&self, id: &str) -> Result<(), Failure> {
        let path = self.task_file(id);
        fs::remove_file(&path).map_err(|e| cannot("remove", &path, e))
    }

    pub fn socket(&self) -> PathBuf {
        self.root.join("serve.sock")
    }

    /// Held by `serve` as long as it runs. `since` is what `status` reports.
    pub fn serve_lock(&self, since: &str) -> Result<File, Failure> {
        let path = self.root.join("serve.lock");
        let mut file = private_file()
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| cannot("open", &path, e))?;
        // `status` holds it for an instant while it looks.
        let mut tries = 0;
        while let Err(e) = file.try_lock() {
            tries += 1;
            if tries == 20 || !matches!(e, TryLockError::WouldBlock) {
                return Err(Failure::runtime(
                    "another 'spillway-orchestrator serve' is running",
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        file.set_len(0)
            .and_then(|()| file.write_all(since.as_bytes()))
            .map_err(|e| cannot("write", &path, e))?;
        Ok(file)
    }

    /// Since when `serve` runs; `None` when it does not.
    pub fn running_since(&self) -> Result<Option<String>, Failure> {
        let path = self.root.join("serve.lock");
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(cannot("open", &path, e)),
        };
        match file.try_lock_shared() {
            Ok(()) => Ok(None),
            Err(TryLockError::WouldBlock) => {
                let mut since = String::new();
                file.read_to_string(&mut since)
                    .map_err(|e| cannot("read", &path, e))?;
                Ok(Some(since))
            }
            Err(TryLockError::Error(e)) => Err(cannot("lock", &path, e)),
        }
    }
}
