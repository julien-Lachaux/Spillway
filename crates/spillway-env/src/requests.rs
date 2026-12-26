//! Requests for the root service `spillway-env-update` (`spec-spillway-env`, sections 5 and 13).
//!
//! The agent account can only drop a file in a reserved folder. The same rules are applied twice:
//! here, so that a refusal is explained at once, and by the service, which trusts nothing of the
//! file.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway_common::contract::is_dns_label;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{Role, UpdateState, UpdateStatus};
use spillway_common::request::Request;
use spillway_engine::clean_text;

use crate::machine::{read_untrusted, Machine};
use crate::settings::{self, Settings};
use crate::workspaces::store::write_atomically;

/// Owned by the agent account: the only thing it may write for the service.
pub const REQUESTS_DIR: &str = "var/lib/spillway/requests";
/// Owned by root, readable by all: what the service did.
pub const STATUS_DIR: &str = "var/lib/spillway/status";
const MAX_BYTES: u64 = 4096;
const MAX_ENTRIES: usize = 10_000;
const MAX_KEYS_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Update(Version),
    MaxWorkspaces(u32),
    MaxRuns(u32),
    Roles(Vec<Role>),
    Runner(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Runner,
    Roles,
    MaxWorkspaces,
    MaxRuns,
    Update,
}

impl Kind {
    /// In the order the service applies them: a new role before the limit that needs it.
    pub const ALL: [Self; 5] = [
        Self::Runner,
        Self::Roles,
        Self::MaxWorkspaces,
        Self::MaxRuns,
        Self::Update,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Runner => "runner",
            Self::Roles => "roles",
            Self::MaxWorkspaces => "max_workspaces",
            Self::MaxRuns => "max_runs",
            Self::Update => "update",
        }
    }

    pub fn file_name(self) -> String {
        format!("{}.json", self.name())
    }
}

impl Asked {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Update(_) => Kind::Update,
            Self::MaxWorkspaces(_) => Kind::MaxWorkspaces,
            Self::MaxRuns(_) => Kind::MaxRuns,
            Self::Roles(_) => Kind::Roles,
            Self::Runner(_) => Kind::Runner,
        }
    }

    pub fn value(&self) -> Value {
        match self {
            Self::Update(version) => json!(version.to_string()),
            Self::MaxWorkspaces(n) | Self::MaxRuns(n) => json!(n),
            Self::Roles(roles) => json!(roles),
            Self::Runner(name) => json!(name),
        }
    }

    /// The only way in, for a request as for a file: every value is checked for its kind.
    pub fn from_value(kind: Kind, value: &Value) -> Result<Self, ContractError> {
        let wrong = |what: &str| ContractError::invalid(format!("`{}` {what}", kind.name()));
        let number = || {
            value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| wrong("must be a whole number"))
        };
        match kind {
            Kind::Update => value
                .as_str()
                .filter(|v| v.len() <= 64)
                .and_then(|v| Version::parse(v).ok())
                .map(Self::Update)
                .ok_or_else(|| wrong("must be a version such as 1.2.3")),
            Kind::MaxWorkspaces => number().map(Self::MaxWorkspaces),
            Kind::MaxRuns => number().map(Self::MaxRuns),
            Kind::Roles => {
                let mut roles = Vec::new();
                let list = value.as_array().ok_or_else(|| wrong("must be a list"))?;
                for name in list {
                    let role = Role::ALL
                        .into_iter()
                        .find(|r| Some(r.as_str()) == name.as_str())
                        .ok_or_else(|| wrong("holds an unknown role"))?;
                    if role == Role::Sensei {
                        return Err(wrong(
                            "cannot hold sensei: it is the local environment only",
                        ));
                    }
                    if roles.contains(&role) {
                        return Err(wrong("names a role twice"));
                    }
                    roles.push(role);
                }
                if roles.is_empty() {
                    return Err(wrong("would leave the environment without a role"));
                }
                Ok(Self::Roles(roles))
            }
            Kind::Runner => match value {
                Value::Null => Ok(Self::Runner(None)),
                Value::String(name) if is_dns_label(name) => Ok(Self::Runner(Some(name.clone()))),
                _ => Err(wrong("must be the name of an environment, or null")),
            },
        }
    }
}

/// What the rules need to know of the machine. `None`: it cannot be known, and whatever depends
/// on it is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub workspaces: Option<usize>,
    /// Runs waiting or running in the queue of this runner.
    pub queued_runs: Option<usize>,
    /// Whether a `dev` environment has a key for the queue.
    pub attached_devs: Option<bool>,
    pub installed: Version,
}

impl Facts {
    /// `home` is the agent account's: everything read there is its own word.
    pub fn read(machine: &Machine, settings: &Settings, home: &Path) -> Self {
        let count = |folder: PathBuf, extension: Option<&str>| match std::fs::read_dir(folder) {
            Ok(entries) => Some(
                entries
                    .take(MAX_ENTRIES)
                    .filter_map(Result::ok)
                    .filter(|e| {
                        extension.is_none_or(|x| e.path().extension().is_some_and(|y| y == x))
                    })
                    .count(),
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
            Err(_) => None,
        };
        // sshd reads the file root manages where `bootstrap.sh` set it, else the account's own.
        let managed = machine
            .account_name(home)
            .map(|name| machine.path("etc/ssh/authorized_keys").join(name));
        let runner = settings
            .get(settings::RUNNER_USER)
            .map(|name| machine.path("etc/ssh/authorized_keys").join(name));
        let attached = managed
            .into_iter()
            .chain(runner)
            .chain([home.join(".ssh/authorized_keys")])
            .map(|file| holds_queue_key(&file))
            .try_fold(false, |found, one| Some(found | one?));
        let tickets = settings.queue(machine, home).join("queue/tickets");
        // A declared runner without a queue is not a runner whose queue is empty.
        let missing = settings.declares(Role::Runner) && !tickets.is_dir();
        Self {
            workspaces: count(
                home.join(".local/state/spillway/workspaces"),
                Some("workspace"),
            ),
            queued_runs: if missing { None } else { count(tickets, None) },
            attached_devs: attached,
            installed: installed_version(),
        }
    }
}

/// Whether the keys file lets a run queue client in. `None`: it cannot be read.
fn holds_queue_key(file: &Path) -> Option<bool> {
    match read_untrusted(file, MAX_KEYS_BYTES) {
        Ok(bytes) => Some(
            String::from_utf8_lossy(&bytes)
                .lines()
                .any(|l| !l.trim_start().starts_with('#') && l.contains("runq-gate")),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

pub fn installed_version() -> Version {
    Version::parse(spillway_common::version()).expect("the version of this crate is semver")
}

fn refused(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::UpdateRefused, message)
}

/// Every reason to refuse, given the settings of now.
pub fn validate(asked: &Asked, settings: &Settings, facts: &Facts) -> Result<(), ContractError> {
    let has = |role| settings.roles().is_some_and(|r| r.contains(&role));
    let above = |n: u32, key: &str| {
        let ceiling = settings.count(key);
        if n <= ceiling {
            return Ok(());
        }
        Err(ContractError::new(
            ErrorCode::LimitAboveCeiling,
            format!("{n} is above the ceiling of {ceiling} ({key}), which only root raises"),
        )
        .detail("ceiling", ceiling))
    };
    match asked {
        Asked::Update(version) => {
            if !version.pre.is_empty() || !version.build.is_empty() {
                return Err(refused(
                    "only stable releases are installed, not pre-releases",
                ));
            }
            if *version <= facts.installed {
                return Err(refused(format!(
                    "{version} is not newer than {}: a version is never downgraded",
                    facts.installed
                ))
                .detail("installed", facts.installed.to_string()));
            }
        }
        Asked::MaxWorkspaces(max) => {
            above(*max, settings::MAX_WORKSPACES_CEILING)?;
            let used = facts
                .workspaces
                .ok_or_else(|| refused("the existing workspaces cannot be counted"))?;
            if used > *max as usize {
                return Err(ContractError::invalid(format!(
                    "{used} workspaces exist: remove some before lowering the limit to {max}"
                ))
                .detail("workspaces", used));
            }
        }
        Asked::MaxRuns(max) => {
            if !has(Role::Runner) {
                return Err(ContractError::invalid(
                    "max_runs needs the runner role, which this environment does not declare",
                ));
            }
            above(*max, settings::MAX_RUNS_CEILING)?;
            if *max == 0 && facts.queued_runs != Some(0) {
                return Err(ContractError::invalid(
                    "runs are queued: wait for them before allowing none",
                ));
            }
        }
        Asked::Roles(roles) => {
            let removes = |role| settings.may_have_role(role) && !roles.contains(&role);
            if removes(Role::Dev) && facts.workspaces != Some(0) {
                return Err(ContractError::invalid(
                    "dev cannot be removed while workspaces exist (or they cannot be counted)",
                )
                .detail("workspaces", json!(facts.workspaces)));
            }
            if removes(Role::Runner) {
                if facts.queued_runs != Some(0) {
                    return Err(ContractError::invalid(
                        "runner cannot be removed while its queue is not empty (or cannot be read)",
                    )
                    .detail("queued_runs", json!(facts.queued_runs)));
                }
                if facts.attached_devs != Some(false) {
                    return Err(ContractError::invalid(
                        "runner cannot be removed while a dev environment is attached to it: \
                         root removes its file from /etc/spillway/runner-clients, then runs \
                         `bootstrap.sh keys`",
                    ));
                }
            }
        }
        Asked::Runner(None) => {}
        Asked::Runner(Some(name)) => {
            if !has(Role::Dev) {
                return Err(ContractError::invalid(
                    "only a dev environment offloads its runs to a runner",
                ));
            }
            let itself = settings.get(settings::ENV_NAME) == Some(name);
            if itself && !has(Role::Runner) {
                return Err(ContractError::invalid(format!(
                    "{name} is this environment, which is not a runner"
                )));
            }
            if !itself && settings.get(settings::RUNNER) != Some(name) {
                return Err(refused(format!(
                    "this environment cannot verify that {name} is a runner: root attaches it \
                     (runq-client-setup, then SPILLWAY_RUNNER in environment.conf)"
                )));
            }
        }
    }
    Ok(())
}

/// The argument of each command. `request-limit` takes one of two.
pub fn asked(request: &Request) -> Result<Asked, ContractError> {
    let (name, kind) = match request.command.as_str() {
        "environment.request-update" => ("version", Kind::Update),
        "environment.request-roles" => ("roles", Kind::Roles),
        "environment.request-runner" => ("runner", Kind::Runner),
        _ => {
            request.allow_args(&["max_workspaces", "max_runs"])?;
            let given = |name: &str| request.args.get(name).filter(|v| !v.is_null());
            return match (given("max_workspaces"), given("max_runs")) {
                (Some(n), None) => Asked::from_value(Kind::MaxWorkspaces, n),
                (None, Some(n)) => Asked::from_value(Kind::MaxRuns, n),
                _ => Err(ContractError::invalid(
                    "give one of `max_workspaces` and `max_runs`",
                )),
            };
        }
    };
    request.allow_args(&[name])?;
    // `runner: null` means "run locally"; an absent argument is a mistake.
    let value = request
        .args
        .get(name)
        .ok_or_else(|| ContractError::invalid(format!("`{name}` is required")))?;
    Asked::from_value(kind, value)
}

/// What a request file holds.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestFile {
    pub format: u32,
    pub value: Value,
}

/// What the service says of the last request of a kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub format: u32,
    pub value: Value,
    pub state: UpdateState,
    pub message: Option<String>,
    /// Unix seconds.
    pub at: u64,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Validate, then leave the file for the service. A new request replaces the one of its kind.
pub fn submit(machine: &Machine, settings: &Settings, asked: &Asked) -> Result<(), ContractError> {
    let home = machine
        .home
        .as_deref()
        .ok_or_else(|| ContractError::new(ErrorCode::Internal, "the home folder is not known"))?;
    validate(asked, settings, &Facts::read(machine, settings, home))?;
    let folder = machine.path(REQUESTS_DIR);
    if !folder.is_dir() {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "the update service is not installed: root must run `spillway-env setup`",
        ));
    }
    let file = RequestFile {
        format: 1,
        value: asked.value(),
    };
    let text = serde_json::to_vec(&file).expect("a request serializes");
    write_atomically(&folder.join(asked.kind().file_name()), &text, 0o600).map_err(|e| {
        ContractError::new(ErrorCode::Internal, format!("cannot drop the request: {e}"))
    })
}

pub fn status_file(machine: &Machine, kind: Kind) -> PathBuf {
    machine.path(STATUS_DIR).join(kind.file_name())
}

pub fn read_status(machine: &Machine, kind: Kind) -> Option<Status> {
    let bytes = read_untrusted(&status_file(machine, kind), MAX_BYTES).ok()?;
    serde_json::from_slice::<Status>(&bytes)
        .ok()
        .filter(|s| s.format == 1)
}

pub fn read_request(file: &Path) -> Result<Value, String> {
    let bytes = read_untrusted(file, MAX_BYTES).map_err(|e| e.to_string())?;
    let request: RequestFile =
        serde_json::from_slice(&bytes).map_err(|_| "it is not a request".to_string())?;
    if request.format != 1 {
        return Err("its format is not known".into());
    }
    Ok(request.value)
}

/// `update` of `environment.info` on a local environment: the last direct update.
pub fn local_update_status(machine: &Machine) -> Option<UpdateStatus> {
    let file = machine.in_home(crate::update::local::STATUS_FILE)?;
    let bytes = read_untrusted(&file, MAX_BYTES).ok()?;
    let status = serde_json::from_slice::<Status>(&bytes).ok()?;
    let version = Version::parse(status.value.as_str()?).ok()?.to_string();
    Some(UpdateStatus {
        version,
        state: status.state,
        message: status.message.map(|m| clean_text(&m, 500)),
    })
}

/// `update` of `environment.info`: the request not yet handled, else the last outcome.
pub fn update_status(machine: &Machine) -> Option<UpdateStatus> {
    let file = machine.path(REQUESTS_DIR).join(Kind::Update.file_name());
    let pending = read_request(&file)
        .ok()
        .and_then(|v| Asked::from_value(Kind::Update, &v).ok())
        .map(|asked| asked.value());
    let status = read_status(machine, Kind::Update);
    let (value, state, message) = match (pending, status) {
        (Some(value), Some(s)) if s.value == value && s.state == UpdateState::Waiting => {
            (value, s.state, s.message)
        }
        (Some(value), _) => (value, UpdateState::Pending, None),
        (None, Some(s)) => (s.value, s.state, s.message),
        (None, None) => return None,
    };
    let version = Version::parse(value.as_str()?).ok()?.to_string();
    Some(UpdateStatus {
        version,
        state,
        message: message.map(|m| clean_text(&m, 500)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use spillway_common::environment::Kind as EnvKind;

    fn settings(text: &str) -> Settings {
        Settings::from_text(EnvKind::Remote, text)
    }

    fn facts() -> Facts {
        Facts {
            workspaces: Some(0),
            queued_runs: Some(0),
            attached_devs: Some(false),
            installed: Version::new(1, 2, 3),
        }
    }

    fn code(asked: Asked, text: &str, facts: &Facts) -> Option<ErrorCode> {
        validate(&asked, &settings(text), facts)
            .err()
            .map(|e| e.code)
    }

    #[test]
    fn values_are_checked_for_their_kind() {
        for (kind, bad) in [
            (Kind::Update, json!("latest")),
            (Kind::Update, json!("v1.2.3")),
            (Kind::Update, json!("1.2.3; id")),
            (Kind::MaxRuns, json!(-1)),
            (Kind::MaxWorkspaces, json!("2")),
            (Kind::MaxWorkspaces, json!(4_294_967_296u64)),
            (Kind::Roles, json!([])),
            (Kind::Roles, json!(["sensei"])),
            (Kind::Roles, json!(["dev", "dev"])),
            (Kind::Roles, json!(["root"])),
            (Kind::Roles, json!("dev")),
            (Kind::Runner, json!("Not A Name")),
            (Kind::Runner, json!("a\nSPILLWAY_ROOT=/")),
            (Kind::Runner, json!(1)),
        ] {
            assert!(Asked::from_value(kind, &bad).is_err(), "{bad}");
        }
        assert_eq!(
            Asked::from_value(Kind::Runner, &Value::Null),
            Ok(Asked::Runner(None))
        );
    }

    #[test]
    fn a_version_only_goes_up_to_a_stable_release() {
        let update = |v: &str| Asked::Update(Version::parse(v).unwrap());
        assert_eq!(code(update("1.2.4"), "", &facts()), None);
        for bad in ["1.2.3", "1.2.2", "0.9.0", "2.0.0-rc.1", "2.0.0+local"] {
            let got = code(update(bad), "", &facts());
            assert_eq!(got, Some(ErrorCode::UpdateRefused), "{bad}");
        }
    }

    #[test]
    fn limits_stay_under_the_ceiling_and_above_the_use() {
        let above = Some(ErrorCode::LimitAboveCeiling);
        let invalid = Some(ErrorCode::InvalidRequest);
        assert_eq!(code(Asked::MaxWorkspaces(4), "", &facts()), None);
        assert_eq!(code(Asked::MaxWorkspaces(5), "", &facts()), above);
        let used = Facts {
            workspaces: Some(3),
            ..facts()
        };
        assert_eq!(code(Asked::MaxWorkspaces(2), "", &used), invalid);
        let unknown = Facts {
            workspaces: None,
            ..facts()
        };
        assert_eq!(
            code(Asked::MaxWorkspaces(2), "", &unknown),
            Some(ErrorCode::UpdateRefused)
        );
        let runner = "SPILLWAY_ROLES=runner\n";
        assert_eq!(code(Asked::MaxRuns(2), "", &facts()), invalid);
        assert_eq!(code(Asked::MaxRuns(4), runner, &facts()), None);
        assert_eq!(code(Asked::MaxRuns(5), runner, &facts()), above);
        let queued = Facts {
            queued_runs: Some(1),
            ..facts()
        };
        assert_eq!(code(Asked::MaxRuns(0), runner, &queued), invalid);
    }

    #[test]
    fn a_role_is_not_removed_while_it_is_in_use() {
        let both = "SPILLWAY_ROLES=dev,runner\n";
        let invalid = Some(ErrorCode::InvalidRequest);
        let dev = || Asked::Roles(vec![Role::Dev]);
        let runner = || Asked::Roles(vec![Role::Runner]);
        assert_eq!(code(dev(), both, &facts()), None);
        assert_eq!(code(runner(), both, &facts()), None);
        for facts in [
            Facts {
                queued_runs: Some(1),
                ..facts()
            },
            Facts {
                attached_devs: Some(true),
                ..facts()
            },
            Facts {
                attached_devs: None,
                ..facts()
            },
        ] {
            assert_eq!(code(dev(), both, &facts), invalid, "{facts:?}");
        }
        let used = Facts {
            workspaces: Some(1),
            ..facts()
        };
        assert_eq!(code(runner(), both, &used), invalid);
    }

    #[test]
    fn a_runner_is_attached_only_when_it_is_known_to_be_one() {
        let to = |n: &str| Asked::Runner(Some(n.into()));
        let dev = "SPILLWAY_ENV_NAME=dev-1\nSPILLWAY_ROLES=dev\nSPILLWAY_RUNNER=run-1\n";
        assert_eq!(code(Asked::Runner(None), dev, &facts()), None);
        assert_eq!(code(to("run-1"), dev, &facts()), None);
        assert_eq!(
            code(to("run-2"), dev, &facts()),
            Some(ErrorCode::UpdateRefused)
        );
        assert_eq!(
            code(to("dev-1"), dev, &facts()),
            Some(ErrorCode::InvalidRequest)
        );
        let both = "SPILLWAY_ENV_NAME=dev-1\nSPILLWAY_ROLES=dev,runner\n";
        assert_eq!(code(to("dev-1"), both, &facts()), None);
        assert_eq!(
            code(to("run-1"), "SPILLWAY_ROLES=runner\n", &facts()),
            Some(ErrorCode::InvalidRequest)
        );
    }

    #[test]
    fn a_key_file_that_root_manages_attaches_its_client_too() {
        let root = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: root.path().to_path_buf(),
            home: None,
            programs: None,
            uid: Some(0),
            session: None,
        };
        let home = root.path().join("home/spillway-agent");
        std::fs::create_dir_all(&home).unwrap();
        let keys = machine.path("etc/ssh/authorized_keys");
        std::fs::create_dir_all(&keys).unwrap();
        let passwd = format!("spillway-agent:x:1000:1000::{}:/bin/bash\n", home.display());
        std::fs::write(machine.path("etc/passwd"), passwd).unwrap();
        let runner = Settings::from_text(
            EnvKind::Remote,
            "SPILLWAY_ROLES=dev,runner\nSPILLWAY_RUNNER_USER=spillway-runner\n",
        );
        assert_eq!(
            Facts::read(&machine, &runner, &home).attached_devs,
            Some(false)
        );
        // The runner account's file, then the one of a runner installed by hand.
        for name in ["spillway-runner", "spillway-agent"] {
            let line = "restrict,command=\"/usr/local/bin/runq-gate dev-1\" ssh-ed25519 AAAA\n";
            std::fs::write(keys.join(name), line).unwrap();
            assert_eq!(
                Facts::read(&machine, &runner, &home).attached_devs,
                Some(true)
            );
            std::fs::remove_file(keys.join(name)).unwrap();
        }
    }

    #[test]
    fn the_queue_of_a_declared_runner_is_read_where_the_settings_say() {
        let root = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: root.path().to_path_buf(),
            home: None,
            programs: None,
            uid: Some(0),
            session: None,
        };
        let home = root.path().join("home");
        let queued = |text: &str| {
            let settings = Settings::from_text(EnvKind::Remote, text);
            Facts::read(&machine, &settings, &home).queued_runs
        };
        let runner = "SPILLWAY_ROLES=runner\nSPILLWAY_RUNQ_HOME=/var/lib/spillway/runq\n";
        assert_eq!(queued(runner), None, "missing is not empty");
        let tickets = machine.path("var/lib/spillway/runq/queue/tickets");
        std::fs::create_dir_all(&tickets).unwrap();
        assert_eq!(queued(runner), Some(0));
        std::fs::write(tickets.join("000000000001"), "").unwrap();
        assert_eq!(queued(runner), Some(1));
        assert_eq!(queued("SPILLWAY_ROLES=dev\n"), Some(0));
    }

    #[test]
    fn facts_come_from_the_home_of_the_agent() {
        let home = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: home.path().join("root"),
            home: None,
            programs: None,
            uid: Some(0),
            session: None,
        };
        let undeclared = Settings::from_text(EnvKind::Remote, "");
        let none = Facts::read(&machine, &undeclared, home.path());
        assert_eq!(
            (none.workspaces, none.queued_runs, none.attached_devs),
            (Some(0), Some(0), Some(false))
        );
        for file in [
            ".local/state/spillway/workspaces/a.workspace",
            "runq/queue/tickets/000000000001",
        ] {
            let path = home.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        std::fs::create_dir(home.path().join(".ssh")).unwrap();
        std::fs::write(
            home.path().join(".ssh/authorized_keys"),
            "# runq-gate\ncommand=\"/usr/local/bin/runq-gate\" ssh-ed25519 AAAA\n",
        )
        .unwrap();
        let some = Facts::read(&machine, &undeclared, home.path());
        assert_eq!(
            (some.workspaces, some.queued_runs, some.attached_devs),
            (Some(1), Some(1), Some(true))
        );
    }
}
