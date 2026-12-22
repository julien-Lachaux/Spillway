//! What only a local environment (the operator's workstation) does: the operator owns its
//! files, so this account writes its settings and runs its proxy, without root.

pub mod limit;
mod proxy;
pub mod setup;

use std::path::Path;

use spillway_common::envelope::{ContractError, ErrorCode};

use crate::machine::{read_bounded, Machine};
use crate::settings;
use crate::workspaces::store::{canonical, write_atomically, Store};

const MAX_FILE_BYTES: u64 = 64 * 1024;
const STATE_DIR: &str = ".local/state/spillway";

fn internal(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::Internal, message)
}

/// The state folder, for its environment-wide lock and its workspaces.
fn store(machine: &Machine) -> Result<Store, ContractError> {
    machine
        .in_home(STATE_DIR)
        .map(Store::new)
        .ok_or_else(|| internal("the home folder of the account is not known"))
}

/// The text of the local settings file, empty when there is none.
fn read_settings(file: &Path) -> Result<String, ContractError> {
    match read_bounded(file, MAX_FILE_BYTES) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| internal("the settings are not UTF-8")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(internal(format!("cannot read {}: {e}", file.display()))),
    }
}

/// Set `values` in the settings file, keeping its other lines. A link to a file elsewhere is
/// followed, not replaced.
fn write_settings(machine: &Machine, values: &[(&str, String)]) -> Result<(), ContractError> {
    let file = settings::local_file(machine)
        .ok_or_else(|| internal("the home folder of the account is not known"))?;
    let file = canonical(&file);
    let before = read_settings(&file)?;
    let after = values.iter().fold(before.clone(), |text, (key, value)| {
        settings::with_value(&text, key, value)
    });
    if after == before {
        return Ok(());
    }
    write_atomically(&file, after.as_bytes(), 0o600)
        .map_err(|e| internal(format!("cannot write {}: {e}", file.display())))
}
