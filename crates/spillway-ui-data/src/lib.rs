//! Data core of the desktop interface (`specs/spec-ui-data.md`).
//!
//! [`Store`] keeps in SQLite what must survive a restart: the last known state of the
//! environments and the read notifications. [`CurveCache`] keeps the CPU and memory history in
//! memory only: each environment owns its records. Neither talks to an environment.

mod curves;
mod error;
mod migrations;
mod name;
mod purge;
mod store;

pub use curves::{step_for, CurveCache, Range};
pub use error::Error;
pub use purge::{Purged, READ_MARK_DAYS};
pub use store::{default_path, Kind, Saved, Store};
