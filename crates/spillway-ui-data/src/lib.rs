//! Data core of the desktop interface (`specs/spec-ui-data.md`).
//!
//! [`Store`] keeps in SQLite what must survive a restart: the last known state of the
//! environments and the read notifications. [`CurveCache`] keeps the CPU and memory history in
//! memory only: each environment owns its records. Neither talks to an environment.

mod attention;
mod curves;
mod error;
mod groups;
mod migrations;
mod name;
mod projects;
mod purge;
mod reading;
mod snapshot;
mod store;

pub use attention::{
    attention, attention_with, set_read, Issue, Onsets, Override, Overrides, Severity, Task,
    Thresholds, Tracked, What,
};
pub use curves::{step_for, CurveCache, Range};
pub use error::Error;
pub use groups::{groups, GroupValue, KnownGroup, Place, PlaceState};
pub use projects::{projects, Project};
pub use purge::{Purged, READ_MARK_DAYS};
pub use reading::{reading, Reading};
pub use snapshot::{Snapshot, Status};
pub use store::{default_path, Kind, Saved, Store};
