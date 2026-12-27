//! The repositories the operator trusts on this environment: only their agents may share the agent
//! account (`spec-hostile-agent`, section "When isolation is required").
//!
//! On a remote environment the list belongs to the operator account ([`OperatorStore`]), as the
//! approvals do: the agents' account reads it and cannot change it. Until that account writes it,
//! root's setting ([`TRUSTED_REPOS`]) is the list, and the first change starts from it. From then
//! on the setting is not read: a repository that is no longer trusted must not come back.
//!
//! On a local environment, which has one account, the list is the setting.

use std::fs;
use std::io;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;
use spillway_common::operator::OPERATOR_DIR;
use spillway_common::repository::{TrustSource, TrustedRepositories};
use spillway_common::request::{Actor, Request};

use crate::command::{row, Answer};
use crate::local;
use crate::machine::Machine;
use crate::projects;
use crate::repo::layout;
use crate::settings::{is_repository, Settings, Source, TRUSTED_REPOS};
use crate::workspaces::approval::{operator_store, operator_user};

const FILE: &str = "trusted-repos.json";
const MAX_FILE_BYTES: u64 = 64 * 1024;
const FORMAT: u32 = 1;
const ARGUMENT: &str = "repository";

/// The file of the operator account.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    format: u32,
    /// `github.com/owner/repo`.
    repositories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trusted {
    /// As written.
    pub repositories: Vec<String>,
    pub source: TrustSource,
    /// Why the list cannot be used: nothing is trusted then.
    pub problem: Option<String>,
}

impl Trusted {
    /// What the setting says; nothing when its value is refused.
    pub fn of_settings(settings: &Settings) -> Self {
        Self {
            repositories: settings.trusted().into_iter().map(String::from).collect(),
            source: TrustSource::Settings,
            problem: settings
                .is_invalid(TRUSTED_REPOS)
                .then(|| format!("invalid value of {TRUSTED_REPOS}")),
        }
    }

    pub fn load(machine: &Machine, settings: &Settings) -> Self {
        let read = match settings.kind {
            Kind::Local => Ok(None),
            Kind::Remote => of_operator(machine, settings),
        };
        let (repositories, problem) = match read {
            Ok(None) => return Self::of_settings(settings),
            Ok(Some(repositories)) => (repositories, None),
            // Never a fallback to the setting: it may name what is no longer trusted.
            Err(problem) => (Vec::new(), Some(problem)),
        };
        Self {
            repositories,
            source: TrustSource::Operator,
            problem,
        }
    }

    /// Whether the operator trusts the repository, given by its
    /// [`identity`](crate::repo::url::identity). It is the repository that is trusted, not a
    /// folder: another one cloned under the same name is not. Neither is a clone whose repository
    /// cannot be told.
    pub fn trusts(&self, repository: Option<&str>) -> bool {
        repository.is_some_and(|repo| has(&self.repositories, repo))
    }

    /// Whether the setting is there and has no effect.
    pub fn replaces_setting(&self, settings: &Settings) -> bool {
        self.source == TrustSource::Operator
            && (settings.get(TRUSTED_REPOS).is_some() || settings.is_invalid(TRUSTED_REPOS))
    }
}

fn has(list: &[String], repository: &str) -> bool {
    list.iter().any(|r| r.eq_ignore_ascii_case(repository))
}

/// The list of the operator account. `None`: it has written none.
fn of_operator(machine: &Machine, settings: &Settings) -> Result<Option<Vec<String>>, String> {
    let folder = machine.path(OPERATOR_DIR);
    let absent = |path| {
        fs::symlink_metadata(path).is_err_and(|e: io::Error| e.kind() == io::ErrorKind::NotFound)
    };
    // `setup` has not made the folder: no list was ever written there.
    if absent(folder.clone()) {
        return Ok(None);
    }
    let store = match operator_store(machine, settings) {
        Ok(store) => store,
        Err(_) if absent(folder.join(FILE)) => return Ok(None),
        Err(why) => return Err(why),
    };
    match store.read(FILE, MAX_FILE_BYTES)? {
        Some(bytes) => parse(&bytes).map(Some),
        None => Ok(None),
    }
}

fn parse(bytes: &[u8]) -> Result<Vec<String>, String> {
    let given: Given =
        serde_json::from_slice(bytes).map_err(|e| format!("{FILE} is not readable: {e}"))?;
    if given.format != FORMAT {
        return Err(format!("{FILE} has the unknown format {}", given.format));
    }
    if !given.repositories.iter().all(|r| is_repository(r)) {
        return Err(format!("{FILE} names something that is not a repository"));
    }
    Ok(given.repositories)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Add,
    Remove,
}

impl Change {
    fn apply(self, mut list: Vec<String>, repository: &str) -> Vec<String> {
        match self {
            Self::Add if has(&list, repository) => {}
            Self::Add => list.push(repository.into()),
            Self::Remove => list.retain(|r| !r.eq_ignore_ascii_case(repository)),
        }
        list
    }
}

/// The `trust.*` commands.
pub fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<Answer, ContractError> {
    let change = match request.command.as_str() {
        "trust.add" => Change::Add,
        "trust.remove" => Change::Remove,
        _ => {
            request.allow_args(&[])?;
            return Ok(answer(machine, settings));
        }
    };
    request.allow_args(&[ARGUMENT])?;
    // Who may comes first: nothing is said of the argument to anyone else.
    may_change(machine, settings, request.actor.clone())?;
    let repository = request
        .args
        .get(ARGUMENT)
        .and_then(Value::as_str)
        .filter(|r| is_repository(r))
        .ok_or_else(|| {
            ContractError::invalid(format!(
                "`{ARGUMENT}` must be one repository, as github.com/owner/repo"
            ))
        })?;
    match settings.kind {
        Kind::Remote => change_remote(machine, settings, change, repository)?,
        Kind::Local => change_local(machine, change, repository)?,
    }
    Ok(answer(machine, &Settings::load(machine)))
}

fn is_operator_account(machine: &Machine, settings: &Settings) -> bool {
    let account = machine.account(operator_user(settings));
    account.is_some() && account.map(|a| a.uid) == machine.uid
}

/// On a remote environment the account decides, whatever the request declares.
fn may_change(machine: &Machine, settings: &Settings, actor: Actor) -> Result<(), ContractError> {
    let refused = |why: String| Err(ContractError::new(ErrorCode::NotPermitted, why));
    match settings.kind {
        Kind::Remote if !is_operator_account(machine, settings) => refused(format!(
            "only the operator account ({}) changes the trusted repositories",
            operator_user(settings)
        )),
        Kind::Local if actor != Actor::Operator => refused(
            "only the operator changes the trusted repositories: `--actor operator`, or the \
             identity of `spillway-env identity export --human`"
                .into(),
        ),
        _ => Ok(()),
    }
}

/// The list of the setting, for a change that replaces it. Refused when it cannot be told: writing
/// would lose, without a word, the repositories that are meant there.
fn to_start_from(settings: &Settings) -> Result<Vec<String>, String> {
    if !matches!(settings.source, Source::Read(_)) {
        return Err("no readable settings file: run spillway-env setup".into());
    }
    let setting = Trusted::of_settings(settings);
    match setting.problem {
        Some(problem) => Err(format!("{problem}: correct the settings first")),
        None => Ok(setting.repositories),
    }
}

fn change_remote(
    machine: &Machine,
    settings: &Settings,
    change: Change,
    repository: &str,
) -> Result<(), ContractError> {
    let not_ready = |why: String| ContractError::new(ErrorCode::NotConfigured, why);
    let store = operator_store(machine, settings).map_err(not_ready)?;
    store
        .update(FILE, MAX_FILE_BYTES, |before| {
            let before = match before {
                Some(bytes) => parse(&bytes)?,
                // The repositories root trusted until now stay trusted.
                None => to_start_from(settings)?,
            };
            serde_json::to_vec(&Given {
                format: FORMAT,
                repositories: change.apply(before, repository),
            })
            .map_err(|e| e.to_string())
        })
        .map_err(not_ready)
}

fn change_local(machine: &Machine, change: Change, repository: &str) -> Result<(), ContractError> {
    let store = local::store(machine)?;
    let _environment = store.lock_environment()?;
    let settings = Settings::load(machine);
    let before = to_start_from(&settings)
        .map_err(|why| ContractError::new(ErrorCode::NotConfigured, why))?;
    let list = change.apply(before, repository).join(",");
    local::write_setting(
        machine,
        TRUSTED_REPOS,
        Some(list).filter(|list| !list.is_empty()),
    )
}

fn answer(machine: &Machine, settings: &Settings) -> Answer {
    let Trusted {
        repositories,
        source,
        problem,
    } = Trusted::load(machine, settings);
    // The operator account cannot look at the projects.
    let shared = if is_operator_account(machine, settings) {
        None
    } else {
        let root = layout::root(machine, settings).ok();
        root.map(|root| projects::is_shared(settings, &root))
    };
    let list = TrustedRepositories {
        repositories,
        source,
        shared,
        problem,
    };
    Answer::Other {
        json: json!(list),
        text: text(&list),
    }
}

fn text(list: &TrustedRepositories) -> String {
    let mut text: String = list
        .repositories
        .iter()
        .map(|repository| row("TRUSTED", repository))
        .collect();
    if list.repositories.is_empty() {
        text = row("TRUSTED", "(none)");
    }
    if let Some(problem) = &list.problem {
        text += &row("PROBLEM", problem);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(of: &[&str]) -> Vec<String> {
        of.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_repository_is_there_once_whatever_its_case() {
        let one = Change::Add.apply(Vec::new(), "github.com/Acme/demo");
        assert_eq!(one, ["github.com/Acme/demo"]);
        assert_eq!(Change::Add.apply(one.clone(), "github.com/acme/Demo"), one);
        let two = Change::Add.apply(one, "gitlab.com/a/b/c");
        let left = Change::Remove.apply(two.clone(), "GitHub.com/acme/demo");
        assert_eq!(left, ["gitlab.com/a/b/c"]);
        assert_eq!(Change::Remove.apply(two.clone(), "github.com/x/y"), two);
    }

    #[test]
    fn a_file_that_is_not_a_list_of_repositories_is_refused() {
        let good = r#"{"format":1,"repositories":["github.com/acme/demo"]}"#;
        assert_eq!(parse(good.as_bytes()), Ok(list(&["github.com/acme/demo"])));
        for bad in [
            "",
            "[]",
            r#"{"repositories":[]}"#,
            r#"{"format":2,"repositories":[]}"#,
            r#"{"format":1,"repositories":["github.com/acme/*"]}"#,
            r#"{"format":1,"repositories":["github.com/acme/demo","demo"]}"#,
            r#"{"format":1,"repositories":["https://github.com/acme/demo"]}"#,
            r#"{"format":1,"repositories":[],"all":true}"#,
        ] {
            assert!(parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_invalid_setting_trusts_nothing_and_says_so() {
        let of = |value: &str| {
            let text = format!("{TRUSTED_REPOS}={value}\n");
            Trusted::of_settings(&Settings::from_text(Kind::Remote, &text))
        };
        let good = of("github.com/Acme/demo, gitlab.com/a/b/c");
        assert_eq!((good.repositories.len(), good.problem.clone()), (2, None));
        assert!(good.trusts(Some("github.com/acme/demo")));
        assert!(!good.trusts(Some("gitlab.com/acme/demo")) && !good.trusts(None));
        let bad = of("github.com/acme/demo, what");
        assert!(bad.repositories.is_empty() && bad.problem.is_some());
        assert!(!bad.trusts(Some("github.com/acme/demo")));
    }
}
