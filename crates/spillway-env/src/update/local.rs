//! The update of a local environment: the operator owns the binaries, so `request-update`
//! installs the release directly, under the rules of the service (signed official release, never
//! older, only while nothing runs).

use std::fs;

use semver::Version;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::UpdateState;

use super::{create_dir, idle, release, swap};
use crate::install::Local;
use crate::machine::Machine;
use crate::requests::{self, Status};
use crate::workspaces::store::write_atomically;
use crate::workspaces::STATE_DIR;

/// The last update of a local environment, for `environment.info`.
pub const STATUS_FILE: &str = ".local/state/spillway/update.json";
const WORK_DIR: &str = ".local/state/spillway/staging";

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

fn busy(why: String) -> ContractError {
    ContractError::new(
        ErrorCode::Busy,
        format!("{why}: ask again when nothing runs"),
    )
}

/// Download `names` at `version`, verified, and put them in the operator's folder.
async fn fetch_and_install(
    machine: &Machine,
    local: &Local,
    version: &Version,
    names: &[&str],
) -> Result<(), ContractError> {
    let state = machine
        .in_home(STATE_DIR)
        .ok_or_else(|| failure("the home folder is not known"))?;
    let work = machine
        .in_home(WORK_DIR)
        .ok_or_else(|| failure("the home folder is not known"))?;
    release::key(machine).map_err(|why| ContractError::new(ErrorCode::NotConfigured, why))?;
    let _ = fs::remove_dir_all(&work);
    create_dir(&work, 0o700)
        .and_then(|()| fs::create_dir_all(&local.dir))
        .map_err(|e| failure(format!("cannot create a work folder: {e}")))?;
    let done = async {
        release::download(machine, version, names, &work).map_err(failure)?;
        // Again after the download: something may have started meanwhile.
        let _locks = idle::lock(&state).map_err(busy)?;
        swap::install(machine, &local.dir, version, names, &work)
            .await
            .map_err(failure)?;
        local.record(version, names).map_err(failure)
    }
    .await;
    let _ = fs::remove_dir_all(&work);
    done
}

/// Add one binary of a role, at the version in place. A file already there is left as it is.
pub async fn add(machine: &Machine, name: &str) -> Result<(), ContractError> {
    let local = Local::of(machine).ok_or_else(|| failure("the home folder is not known"))?;
    if local.dir.join(name).symlink_metadata().is_ok() {
        return Ok(());
    }
    let _install = local.lock().map_err(busy)?;
    fetch_and_install(machine, &local, &requests::installed_version(), &[name]).await
}

/// Switch every installed binary to `version`, already checked to be a newer stable release.
pub async fn update(machine: &Machine, version: &Version) -> Result<(), ContractError> {
    let (Some(local), Some(state)) = (Local::of(machine), machine.in_home(STATE_DIR)) else {
        return Err(failure("the home folder is not known"));
    };
    let Some(uid) = machine.uid else {
        return Err(failure("the account is not known"));
    };
    let _install = local.lock().map_err(busy)?;
    let names = local.ours()?;
    if !names.contains(&"spillway-env") {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "spillway-env was not installed by `spillway-env install`: nothing to update",
        ));
    }
    // Asked before the download too, which a busy environment would repeat for nothing.
    drop(idle::lock(&state).map_err(busy)?);
    idle::no_agent(machine, uid).map_err(busy)?;
    let result = fetch_and_install(machine, &local, version, &names).await;
    // A refusal for being busy is not an outcome: nothing was tried.
    if result.as_ref().is_err_and(|e| e.code == ErrorCode::Busy) {
        return result;
    }
    let status = Status {
        format: 1,
        value: version.to_string().into(),
        state: match result {
            Ok(()) => UpdateState::Done,
            Err(_) => UpdateState::Failed,
        },
        message: result.as_ref().err().map(|e| e.message.clone()),
        at: requests::now(),
    };
    if let Some(file) = machine.in_home(STATUS_FILE) {
        let text = serde_json::to_vec(&status).expect("a status serializes");
        if let Err(e) = write_atomically(&file, &text, 0o600) {
            crate::log(&format!("cannot write {}: {e}", file.display()));
        }
    }
    result
}
