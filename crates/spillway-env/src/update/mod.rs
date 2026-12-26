//! `spillway-env self-update`: what the root service `spillway-env-update` runs. It applies the
//! requests of the agent account after checking them again, and switches the binaries to a
//! verified official release when nothing runs.

mod idle;
pub mod local;
pub(crate) mod release;
mod swap;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use semver::Version;
use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{AutoUpdate, Kind as EnvKind, Role, UpdateState};

use crate::command::Answer;
use crate::install;
use crate::local::{remove_remote_setting, write_remote_settings};
use crate::machine::{Account, Machine};
use crate::repo::layout;
use crate::requests::{self, Asked, Facts, Kind, Status};
use crate::settings::{self, Settings, Source};
use crate::workspaces::store::write_atomically;
use crate::workspaces::STATE_DIR;

pub use swap::BIN_DIR;

/// Folders of the service, owned by root except the requests.
pub const SERVICE_DIR: &str = "var/lib/spillway";
const WORK_DIR: &str = "var/lib/spillway/staging";
const LOCK_FILE: &str = "var/lib/spillway/self-update.lock";
/// When the releases were last looked at.
const CHECKED_FILE: &str = "var/lib/spillway/status/checked";
const CHECK_EVERY: u64 = 24 * 3600;
const ORCHESTRATOR: &str = "spillway-orchestrator";

enum Outcome {
    Done,
    /// Kept for a later run.
    Waiting(String),
    Refused(String),
    Failed(String),
}

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

struct Service<'a> {
    machine: &'a Machine,
    agent: Account,
    work: PathBuf,
}

pub async fn run(machine: &Machine, agent_user: &str) -> Result<Answer, ContractError> {
    if !machine.is_root() {
        return Err(ContractError::new(
            ErrorCode::NotPermitted,
            "self-update is run by the root service only",
        ));
    }
    let settings = Settings::load(machine);
    if settings.kind != EnvKind::Remote || !matches!(settings.source, Source::Read(_)) {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "self-update needs the settings file of a remote environment",
        ));
    }
    let agent = machine.account(agent_user).ok_or_else(|| {
        ContractError::new(
            ErrorCode::NotConfigured,
            format!("no account {agent_user} on this environment"),
        )
    })?;
    // Closed to the agent account, which could otherwise hold it for ever.
    let lock = install::lock_file(&machine.path(LOCK_FILE))
        .map_err(|e| failure(format!("cannot open the lock of the service: {e}")))?;
    lock.try_lock()
        .map_err(|_| ContractError::new(ErrorCode::Busy, "an update is already running"))?;
    // Never during a migration, nor on a layout these files do not know.
    layout::check_layout(machine, &settings)?;

    let work = machine.path(WORK_DIR);
    let _ = fs::remove_dir_all(&work);
    create_dir(&work, 0o700).map_err(|e| failure(format!("cannot create a work folder: {e}")))?;
    let service = Service {
        machine,
        agent,
        work,
    };
    let mut handled = Vec::new();
    for kind in Kind::ALL {
        if let Some(entry) = service.request(kind).await? {
            handled.push(entry);
        }
    }
    // Only a request that is being honoured replaces the daily look: a refused or a failed one
    // could be dropped before every run.
    let updating = handled.iter().any(|h| {
        h["kind"] == Kind::Update.name()
            && (h["state"] == json!(UpdateState::Done) || h["state"] == json!(UpdateState::Waiting))
    });
    if !updating {
        if let Some(entry) = service.automatic().await? {
            handled.push(entry);
        }
    }
    let _ = fs::remove_dir_all(&service.work);
    let text = match handled.is_empty() {
        true => "nothing to do\n".to_string(),
        false => handled.iter().map(|h| format!("{h}\n")).collect::<String>(),
    };
    Ok(Answer::Other {
        json: json!({ "handled": handled }),
        text,
    })
}

/// Take away what the agent account left at `path`, without ever walking a tree: it can make one
/// deeper than the stack of this process. A folder that is not empty is only set aside.
fn discard(path: &Path) {
    if fs::remove_file(path).is_ok() || fs::remove_dir(path).is_ok() {
        return;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".discarded-{nanos}"));
    let _ = fs::rename(path, aside);
}

pub fn create_dir(dir: &Path, mode: u32) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(mode))?;
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

impl Service<'_> {
    fn report(&self, kind: Kind, value: &Value, outcome: &Outcome) -> Result<Value, ContractError> {
        let (state, message) = match outcome {
            Outcome::Done => (UpdateState::Done, None),
            Outcome::Waiting(why) => (UpdateState::Waiting, Some(why.clone())),
            Outcome::Refused(why) => (UpdateState::Refused, Some(why.clone())),
            Outcome::Failed(why) => (UpdateState::Failed, Some(why.clone())),
        };
        let status = Status {
            format: 1,
            value: value.clone(),
            state,
            message: message.clone(),
            at: requests::now(),
        };
        let file = requests::status_file(self.machine, kind);
        let text = serde_json::to_vec(&status).expect("a status serializes");
        write_atomically(&file, &text, 0o644)
            .and_then(|()| world_readable(&file))
            .map_err(|e| failure(format!("cannot write {}: {e}", file.display())))?;
        Ok(json!({ "kind": kind.name(), "state": state, "message": message }))
    }

    /// Handle the request of a kind, if one is there.
    async fn request(&self, kind: Kind) -> Result<Option<Value>, ContractError> {
        let folder = self.machine.path(requests::REQUESTS_DIR);
        let file = folder.join(kind.file_name());
        // Taken out of the way first: a newer request is never removed with this one.
        let claimed = folder.join(format!(".{}.claimed", kind.name()));
        // A folder cannot be renamed over: one left here would stop every run.
        if claimed.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            discard(&claimed);
        }
        match fs::rename(&file, &claimed) {
            Ok(()) => {}
            // One left by a run that was stopped is still to be done.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if claimed.symlink_metadata().is_err() {
                    return Ok(None);
                }
            }
            Err(e) => return Err(failure(format!("cannot take {}: {e}", file.display()))),
        }
        let parsed = requests::read_request(&claimed)
            .map_err(|why| format!("invalid request: {why}"))
            .and_then(|v| Asked::from_value(kind, &v).map_err(|e| e.message));
        let (value, outcome) = match parsed {
            Ok(asked) => (asked.value(), self.apply(&asked).await),
            Err(why) => (Value::Null, Outcome::Refused(why)),
        };
        if matches!(outcome, Outcome::Waiting(_)) {
            // Put back, unless a newer one has arrived.
            let _ = fs::hard_link(&claimed, &file);
        }
        discard(&claimed);
        self.report(kind, &value, &outcome).map(Some)
    }

    async fn apply(&self, asked: &Asked) -> Outcome {
        let settings = Settings::load(self.machine);
        let facts = Facts::read(self.machine, &settings, &self.agent.home);
        if let Err(error) = requests::validate(asked, &settings, &facts) {
            return Outcome::Refused(error.message);
        }
        match asked {
            Asked::Update(version) => self.switch(version).await,
            Asked::Roles(roles) => self.roles(roles).await,
            Asked::MaxWorkspaces(n) => {
                self.write(asked, settings::MAX_WORKSPACES, Some(n.to_string()))
            }
            Asked::MaxRuns(n) => self.write(asked, settings::MAX_RUNS, Some(n.to_string())),
            Asked::Runner(name) => self.write(asked, settings::RUNNER, name.clone()),
        }
    }

    /// Change one setting (`None` removes it), with no `up` in between the check and the write.
    fn write(&self, asked: &Asked, key: &str, value: Option<String>) -> Outcome {
        let _locks = match idle::lock(&self.agent.home.join(STATE_DIR)) {
            Ok(locks) => locks,
            Err(why) => return Outcome::Waiting(why),
        };
        let settings = Settings::load(self.machine);
        let facts = Facts::read(self.machine, &settings, &self.agent.home);
        if let Err(error) = requests::validate(asked, &settings, &facts) {
            return Outcome::Refused(error.message);
        }
        let Source::Read(file) = &settings.source else {
            return Outcome::Failed("the settings file cannot be read".into());
        };
        let written = match value {
            Some(value) => write_remote_settings(file, &[(key, value)]),
            None => remove_remote_setting(file, key),
        };
        match written {
            Ok(()) => Outcome::Done,
            Err(error) => Outcome::Failed(error.message),
        }
    }

    /// The orchestrator's binary follows its role.
    async fn roles(&self, roles: &[Role]) -> Outcome {
        let binary = self.machine.path(BIN_DIR).join(ORCHESTRATOR);
        let wanted = roles.contains(&Role::Orchestrator);
        if wanted && !binary.is_file() {
            let version = requests::installed_version();
            let names = [ORCHESTRATOR];
            let installed = async {
                release::download(self.machine, &version, &names, &self.work)?;
                self.replace(&version, &names).await
            };
            if let Err(why) = installed.await {
                return Outcome::Failed(why);
            }
        }
        let names: Vec<_> = roles.iter().map(|r| r.as_str()).collect();
        let asked = Asked::Roles(roles.to_vec());
        let outcome = self.write(&asked, settings::ROLES, Some(names.join(",")));
        if matches!(outcome, Outcome::Done) && !wanted {
            match fs::remove_file(&binary) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    return Outcome::Failed(format!("cannot remove {ORCHESTRATOR}: {e}"));
                }
                _ => {}
            }
        }
        outcome
    }

    fn quiet(&self) -> Result<idle::Locks, String> {
        let locks = idle::lock(&self.agent.home.join(STATE_DIR))?;
        idle::no_agent(self.machine, self.agent.uid)?;
        Ok(locks)
    }

    /// Put the downloaded binaries in place and tell `install` about them.
    async fn replace(&self, version: &Version, names: &[&str]) -> Result<(), String> {
        let _install = install::system_lock(self.machine)?;
        let folder = self.machine.path(BIN_DIR);
        swap::install(self.machine, &folder, version, names, &self.work).await?;
        // The binaries are in place: the update is done even if the record is not.
        if let Err(why) = install::record_system(self.machine, version, names) {
            crate::log(&format!("the install record is not updated: {why}"));
        }
        Ok(())
    }

    /// Download, verify, then switch when nothing runs.
    async fn switch(&self, version: &Version) -> Outcome {
        // Asked before the download, which a busy environment would repeat for nothing.
        if let Err(why) = self.quiet() {
            return Outcome::Waiting(why);
        }
        let names = swap::installed(self.machine);
        if let Err(why) = release::download(self.machine, version, &names, &self.work) {
            return Outcome::Failed(why);
        }
        let _locks = match self.quiet() {
            Ok(locks) => locks,
            Err(why) => return Outcome::Waiting(why),
        };
        match self.replace(version, &names).await {
            Ok(()) => Outcome::Done,
            Err(why) => Outcome::Failed(why),
        }
    }

    /// The daily look at the releases, as `SPILLWAY_AUTO_UPDATE` allows.
    async fn automatic(&self) -> Result<Option<Value>, ContractError> {
        let mode = match Settings::load(self.machine).auto_update() {
            Some(AutoUpdate::Off) | None => return Ok(None),
            Some(mode) => mode,
        };
        let checked = self.machine.path(CHECKED_FILE);
        let last = fs::read_to_string(&checked)
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok());
        let now = requests::now();
        if last.is_some_and(|at| now >= at && now - at < CHECK_EVERY) {
            return Ok(None);
        }
        let remember = || {
            write_atomically(&checked, format!("{now}\n").as_bytes(), 0o644)
                .map_err(|e| failure(format!("cannot write {}: {e}", checked.display())))
        };
        // Without a key nothing can be installed: nothing is looked up.
        if release::key(self.machine).is_err() {
            return Ok(None);
        }
        let current = requests::installed_version();
        let versions = match release::versions(self.machine, &self.work) {
            Ok(versions) => versions,
            Err(why) => {
                remember()?;
                crate::log(&why);
                return Ok(None);
            }
        };
        let Some(version) = newest(&versions, &current, mode) else {
            remember()?;
            return Ok(None);
        };
        let value = json!(version.to_string());
        // A release that failed here is not tried again every day by itself.
        let failed = requests::read_status(self.machine, Kind::Update)
            .is_some_and(|s| s.state == UpdateState::Failed && s.value == value);
        if failed {
            remember()?;
            return Ok(None);
        }
        let outcome = self.switch(&version).await;
        // While it waits for an idle moment, the next run looks again.
        if !matches!(outcome, Outcome::Waiting(_)) {
            remember()?;
        }
        self.report(Kind::Update, &value, &outcome).map(Some)
    }
}

/// The newest release `mode` accepts: the same minor for `patch`, the same major for `minor`.
fn newest(versions: &[Version], current: &Version, mode: AutoUpdate) -> Option<Version> {
    versions
        .iter()
        .filter(|v| *v > current && v.major == current.major)
        .filter(|v| mode == AutoUpdate::Minor || v.minor == current.minor)
        .max()
        .cloned()
}

fn world_readable(file: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_updates_stay_within_their_mode() {
        let v = |s: &str| Version::parse(s).unwrap();
        let all = ["1.2.2", "1.2.3", "1.2.9", "1.3.0", "2.0.0"].map(v);
        let current = v("1.2.3");
        assert_eq!(newest(&all, &current, AutoUpdate::Patch), Some(v("1.2.9")));
        assert_eq!(newest(&all, &current, AutoUpdate::Minor), Some(v("1.3.0")));
        assert_eq!(newest(&all, &v("2.0.0"), AutoUpdate::Minor), None);
    }
}
