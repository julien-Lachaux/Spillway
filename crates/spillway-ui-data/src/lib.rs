//! Data core of the desktop interface (`specs/spec-ui-data.md`).
//!
//! [`Store`] keeps in SQLite what must survive a restart: the last known state of the
//! environments and the read notifications. [`CurveCache`] keeps the CPU and memory history in
//! memory only: each environment owns its records. Neither talks to an environment.

mod attention;
mod curves;
mod diff;
mod error;
mod migrations;
mod name;
mod projects;
mod purge;
mod reading;
mod snapshot;
mod store;

pub use attention::{
    attention, attention_github, attention_with, set_read, Issue, Onsets, Override, Overrides,
    RuleToFix, Severity, Task, Thresholds, Tracked, Waiting, What,
};
pub use curves::{step_for, CurveCache, Range};
pub use diff::{diff, whole, Line};
pub use error::Error;
pub use projects::{projects, Project};
pub use purge::{Purged, READ_MARK_DAYS};
pub use reading::{reading, Reading};
pub use snapshot::{Snapshot, Status, Unapproved};
pub use store::{default_path, Kind, Saved, Store};
