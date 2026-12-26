//! Data core of the desktop interface (`specs/spec-ui-data.md`).
//!
//! [`Store`] keeps in SQLite what must survive a restart: the last known state of the
//! environments, the read notifications and what happened to the environments. [`CurveCache`] keeps the CPU and memory history in
//! memory only: each environment owns its records. Neither talks to an environment.

mod alerts;
mod attention;
mod curves;
mod diff;
mod error;
mod events;
mod groups;
mod migrations;
mod name;
mod notices;
mod projects;
mod purge;
mod reading;
mod snapshot;
mod store;

pub use alerts::{alerts, Alert, Notifications, Told};
pub use attention::{
    attention, attention_github, attention_with, set_read, Issue, Onsets, Override, Overrides,
    RuleToFix, Severity, Task, Thresholds, Tracked, Waiting, What,
};
pub use curves::{step_for, CurveCache, Range};
pub use diff::{diff, whole, Line};
pub use error::Error;
pub use events::{observe, observe_orchestrator, Event, Fact, Seen, SeenOrchestrator};
pub use groups::{groups, GroupValue, KnownGroup, Place, PlaceState};
pub use notices::{notices, set_notices_read, Ended, EndedRun, EndedTask, Notice, Tone};
pub use projects::{projects, Project};
pub use purge::{Purged, READ_MARK_DAYS};
pub use reading::{reading, Reading};
pub use snapshot::{Snapshot, Status, Unapproved};
pub use store::{default_path, Kind, Saved, Store};
