//! What only a local environment (the operator's workstation) does: the operator owns its
//! files, so this account writes its settings and runs its proxy, without root.

pub mod limit;
mod proxy;
pub mod requests;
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
pub fn store(machine: &Machine) -> Result<Store, ContractError> {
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

fn with_values(text: &str, values: &[(&str, String)]) -> String {
    values.iter().fold(text.to_string(), |text, (key, value)| {
        settings::with_value(&text, key, value)
    })
}

/// Set `values` in the file of a remote environment, as root. It stays readable by all, whatever
/// the umask.
pub fn write_remote_settings(file: &Path, values: &[(&str, String)]) -> Result<(), ContractError> {
    let file = canonical(file);
    let after = with_values(&read_settings(&file)?, values);
    replace_remote(&file, &after)
}

/// Take `key` out of the file of a remote environment, as root.
pub fn remove_remote_setting(file: &Path, key: &str) -> Result<(), ContractError> {
    let file = canonical(file);
    let after = settings::without(&read_settings(&file)?, key);
    replace_remote(&file, &after)
}

fn replace_remote(file: &Path, after: &str) -> Result<(), ContractError> {
    let failed = |e| internal(format!("cannot write {}: {e}", file.display()));
    write_atomically(file, after.as_bytes(), 0o644).map_err(failed)?;
    #[cfg(unix)]
    std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o644))
        .map_err(failed)?;
    Ok(())
}

/// Take `key` out of the local settings file.
fn remove_setting(machine: &Machine, key: &str) -> Result<(), ContractError> {
    let file = settings::local_file(machine)
        .ok_or_else(|| internal("the home folder of the account is not known"))?;
    let file = canonical(&file);
    let after = settings::without(&read_settings(&file)?, key);
    write_atomically(&file, after.as_bytes(), 0o600)
        .map_err(|e| internal(format!("cannot write {}: {e}", file.display())))
}

/// Set one value of the local settings file, or take it out of there.
pub fn write_setting(
    machine: &Machine,
    key: &str,
    value: Option<String>,
) -> Result<(), ContractError> {
    match value {
        Some(value) => write_settings(machine, &[(key, value)]),
        None => remove_setting(machine, key),
    }
}

/// Set `values` in the settings file of the operator, created when there is none.
pub fn declare(machine: &Machine, values: &[(&str, String)]) -> Result<(), ContractError> {
    let _environment = store(machine)?.lock_environment()?;
    write_settings(machine, values)
}

/// Set `values` in the settings file, keeping its other lines. A link to a file elsewhere is
/// followed, not replaced.
fn write_settings(machine: &Machine, values: &[(&str, String)]) -> Result<(), ContractError> {
    let file = settings::local_file(machine)
        .ok_or_else(|| internal("the home folder of the account is not known"))?;
    let file = canonical(&file);
    let before = read_settings(&file)?;
    let after = with_values(&before, values);
    if after == before {
        return Ok(());
    }
    write_atomically(&file, after.as_bytes(), 0o600)
        .map_err(|e| internal(format!("cannot write {}: {e}", file.display())))
}
