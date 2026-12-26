//! CPU and memory history (`spec-spillway-env`, sections 5 and 15): a collector run by a user
//! service writes one line per minute, `environment.history` reads them back.

pub mod collect;
pub mod history;
mod store;

use std::path::PathBuf;

use crate::machine::Machine;

/// One folder of day files, `None` without a home folder.
fn dir(machine: &Machine) -> Option<PathBuf> {
    machine.in_home(".local/state/spillway/metrics")
}
