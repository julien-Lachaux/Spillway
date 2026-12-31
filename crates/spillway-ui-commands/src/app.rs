//! The state shared by the commands: the database, the curves in memory and the last collection.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use spillway::environments;
use spillway::programs;
use spillway::transport::Program;
use spillway_ui_data::{default_path, CurveCache, Snapshot, Store};

use crate::approvals::Shown;
use crate::errors::ErrorLog;
use crate::news::Ended;
use crate::publication::{OnGithubBySlug, Publications};
use crate::reads::Tasks;
use crate::serving::Serving;
use crate::setup::Ongoing;
use crate::{snapshots, CommandError, Fleet, SshFleet};

/// The view asks for several derived readings at once: they share one collection this long.
const FRESH: Duration = Duration::from_secs(5);
/// What has ended is read page by page and never changes: marking a notification as read must not
/// wait for it again.
const ENDED_FRESH: Duration = Duration::from_secs(60);

/// GitHub counts the requests, two for each workspace.
const GITHUB_FRESH: Duration = Duration::from_secs(60);

/// One collection, made by the first who asks while the others wait for it.
pub(crate) struct Shared<T> {
    /// `None` in place of the time: an action made it old.
    held: Mutex<Option<(Option<Instant>, Arc<T>)>>,
    fresh: Duration,
}

impl<T> Shared<T> {
    fn new(fresh: Duration) -> Self {
        Self {
            held: Mutex::new(None),
            fresh,
        }
    }

    pub fn get(
        &self,
        collect: impl FnOnce() -> Result<T, CommandError>,
    ) -> Result<Arc<T>, CommandError> {
        let mut held = lock(&self.held);
        if let Some((at, value)) = held.as_ref() {
            if at.is_some_and(|at| at.elapsed() < self.fresh) {
                return Ok(value.clone());
            }
        }
        let value = Arc::new(collect()?);
        *held = Some((Some(Instant::now()), value.clone()));
        Ok(value)
    }

    /// The last collection, however old.
    pub fn last(&self) -> Option<Arc<T>> {
        lock(&self.held).as_ref().map(|(_, value)| value.clone())
    }

    pub fn clear(&self) {
        if let Some((at, _)) = lock(&self.held).as_mut() {
            *at = None;
        }
    }
}

/// A command that panicked leaves nothing half done that matters: the others go on.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

pub struct App<F: Fleet = SshFleet> {
    pub(crate) fleet: F,
    pub(crate) store: Mutex<Store>,
    pub(crate) curves: Mutex<CurveCache>,
    /// The folder of the client's configuration.
    pub(crate) config: PathBuf,
    pub(crate) snapshots: Shared<Vec<Snapshot>>,
    pub(crate) tasks: Shared<Tasks>,
    pub(crate) ended: Shared<Ended>,
    pub(crate) on_github: Shared<Option<OnGithubBySlug>>,
    pub(crate) ongoing: Ongoing,
    pub(crate) publications: Publications,
    /// When the open pull requests were last looked at.
    pub(crate) followed: Mutex<Option<Instant>>,
    pub(crate) reviewed: Mutex<Vec<Shown>>,
    /// One change of a mode at a time: two would share a clone, and open two pull requests.
    pub(crate) mode_change: Mutex<()>,
    /// The orchestrator of the workstation, when this application started it.
    pub(crate) serving: Mutex<Option<Serving>>,
    pub(crate) errors: ErrorLog,
}

impl App<SshFleet> {
    /// With the list, the settings and the database of this account.
    pub fn open() -> Result<Self, CommandError> {
        programs::this_is_the_application();
        let config = environments::folder().map_err(|e| CommandError::new("local_data", e))?;
        let database = default_path(&|name| std::env::var_os(name))?;
        Self::new(SshFleet, &database, &config)
    }
}

impl<F: Fleet> App<F> {
    pub fn new(fleet: F, database: &Path, config: &Path) -> Result<Self, CommandError> {
        Ok(Self {
            fleet,
            store: Mutex::new(Store::open(database)?),
            curves: Mutex::new(CurveCache::new()),
            config: config.to_path_buf(),
            snapshots: Shared::new(FRESH),
            tasks: Shared::new(FRESH),
            ended: Shared::new(ENDED_FRESH),
            on_github: Shared::new(GITHUB_FRESH),
            ongoing: Ongoing::default(),
            publications: Mutex::default(),
            followed: Mutex::default(),
            reviewed: Mutex::default(),
            mode_change: Mutex::default(),
            serving: Mutex::default(),
            errors: ErrorLog::beside(database),
        })
    }

    pub(crate) fn environments(&self) -> Result<Arc<Vec<Snapshot>>, CommandError> {
        self.snapshots.get(|| snapshots::collect(self))
    }

    /// After an action: what was collected before no longer holds.
    pub(crate) fn changed(&self) {
        self.snapshots.clear();
        self.tasks.clear();
        self.ended.clear();
        self.on_github.clear();
    }

    /// The gate of every call for one environment: it is in the list under this name, it answers
    /// now, and a contract is shared. Judged at the time of the call, never from what was
    /// collected before.
    pub(crate) fn usable(&self, environment: &str) -> Result<(), CommandError> {
        let listed = self
            .fleet
            .members()
            .map_err(|e| CommandError::new("local_data", e))?
            .iter()
            .any(|m| m.name.as_deref() == Some(environment));
        if !listed {
            return Err(CommandError::new(
                "unknown_environment",
                format!("no environment is named '{environment}'"),
            ));
        }
        self.fleet.version(environment, Program::Env)?;
        Ok(())
    }

    /// Same, for a call to its orchestrator.
    pub(crate) fn usable_orchestrator(&self, environment: &str) -> Result<(), CommandError> {
        self.usable(environment)?;
        self.fleet.version(environment, Program::Orchestrator)?;
        Ok(())
    }
}
