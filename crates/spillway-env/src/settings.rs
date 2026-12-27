//! The settings of the environment (`spec-spillway-env`, section 7): `KEY=VALUE` lines, read as
//! data and never sourced. Root owns the file of a remote environment, the operator the file of
//! a local one.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use spillway_common::contract::is_dns_label;
use spillway_common::environment::{AutoUpdate, Kind, Role};
use spillway_common::operator::{is_account_name, may_exist};
use spillway_engine::{ImageRef, NetworkName};

use crate::machine::{read_bounded, Machine};
use crate::repo::url::identity;

const REMOTE_FILE: &str = "etc/spillway/environment.conf";
const LOCAL_FILE: &str = ".config/spillway/environment.conf";
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Problems listed before "and more": a wrong file must not flood the output.
const MAX_PROBLEMS: usize = 10;

pub const ENV_NAME: &str = "SPILLWAY_ENV_NAME";
pub const DEV_DOMAIN: &str = "SPILLWAY_DEV_DOMAIN";
pub const OPERATOR: &str = "SPILLWAY_OPERATOR";
/// The Unix account of the operator, apart from the agents' (`spillway-operator` by default).
pub use spillway_common::operator::{DEFAULT_OPERATOR_USER, OPERATOR_USER};
pub const MAX_WORKSPACES: &str = "SPILLWAY_MAX_WORKSPACES";
pub const MAX_WORKSPACES_CEILING: &str = "SPILLWAY_MAX_WORKSPACES_CEILING";
pub const MAX_RUNS: &str = "SPILLWAY_MAX_RUNS";
pub const MAX_RUNS_CEILING: &str = "SPILLWAY_MAX_RUNS_CEILING";
pub const AUTO_UPDATE: &str = "SPILLWAY_AUTO_UPDATE";
pub const ROLES: &str = "SPILLWAY_ROLES";
pub const RUNNER: &str = "SPILLWAY_RUNNER";
/// The Unix account of the runs, apart from the agents'. Set with the `runner` role by
/// `bootstrap.sh`, as the next one.
pub const RUNNER_USER: &str = "SPILLWAY_RUNNER_USER";
/// The state of the run queue; `~/runq` when it was installed by hand.
pub const RUNQ_HOME: &str = "SPILLWAY_RUNQ_HOME";
pub const ROOT: &str = "SPILLWAY_ROOT";
pub const EDGE_NETWORK: &str = "SPILLWAY_EDGE_NETWORK";
/// Local environments only: the loopback port of the proxy. A rootless proxy cannot take 80.
pub const PROXY_PORT: &str = "SPILLWAY_PROXY_PORT";
pub const DEFAULT_PROXY_PORT: u16 = 8880;
pub const METRICS_RETENTION_DAYS: &str = "SPILLWAY_METRICS_RETENTION_DAYS";
/// Time limit of a project command whose project asks for none, and the most one may get.
pub const HOOK_TIMEOUT: &str = "SPILLWAY_HOOK_TIMEOUT_SECONDS";
pub const HOOK_TIMEOUT_MAX: &str = "SPILLWAY_HOOK_TIMEOUT_MAX_SECONDS";

/// The container of an isolated agent: its limits, and the image its gateway runs in.
pub const AGENT_CPUS: &str = "SPILLWAY_AGENT_CONTAINER_CPUS";
pub const AGENT_MEMORY: &str = "SPILLWAY_AGENT_CONTAINER_MEMORY";
pub const AGENT_PIDS: &str = "SPILLWAY_AGENT_CONTAINER_PIDS";
pub const GATEWAY_IMAGE: &str = "SPILLWAY_GATEWAY_IMAGE";

/// Repositories whose agents may share the agent account, as `github.com/owner/repo`,
/// comma-separated. Any other is untrusted.
pub const TRUSTED_REPOS: &str = "SPILLWAY_TRUSTED_REPOS";

/// CPUs and memory of all the containers of an isolated workspace together.
pub const WORKSPACE_CPUS: &str = "SPILLWAY_WORKSPACE_CPUS";
pub const WORKSPACE_MEMORY: &str = "SPILLWAY_WORKSPACE_MEMORY";

struct Key {
    name: &'static str,
    /// Name before the `SPILLWAY_` prefix (2026-12-22), read with a warning.
    old: Option<&'static str>,
    valid: fn(&str) -> bool,
}

const fn key(name: &'static str, old: Option<&'static str>, valid: fn(&str) -> bool) -> Key {
    Key { name, old, valid }
}

/// Every key Spillway reads. Others are ignored.
const KEYS: &[Key] = &[
    key(ENV_NAME, Some("ENV_NAME"), is_dns_label),
    key(DEV_DOMAIN, Some("DEV_DOMAIN"), is_domain),
    key(OPERATOR, None, is_person),
    key(OPERATOR_USER, None, is_account_name),
    key(MAX_WORKSPACES, Some("MAX_WORKSPACES"), is_count),
    key(
        MAX_WORKSPACES_CEILING,
        Some("MAX_WORKSPACES_CEILING"),
        is_count,
    ),
    key(MAX_RUNS, Some("MAX_RUNS"), is_count),
    key(MAX_RUNS_CEILING, Some("MAX_RUNS_CEILING"), is_count),
    key(AUTO_UPDATE, Some("AUTO_UPDATE"), |v| {
        parse_auto_update(v).is_some()
    }),
    key(ROLES, None, |v| parse_roles(v).is_some()),
    key(RUNNER, None, is_dns_label),
    key(RUNNER_USER, None, is_account_name),
    key(RUNQ_HOME, None, is_root_path),
    key(METRICS_RETENTION_DAYS, None, |v| {
        v.parse().is_ok_and(|days: u32| (1..=365).contains(&days))
    }),
    key(HOOK_TIMEOUT, None, is_timeout),
    key(HOOK_TIMEOUT_MAX, None, is_timeout),
    key(ROOT, None, is_root_path),
    key(PROXY_PORT, None, is_port),
    key(EDGE_NETWORK, Some("EDGE_NETWORK"), |v| {
        NetworkName::new(v).is_ok()
    }),
    key(
        "SPILLWAY_WORKSPACE_CONTAINER_CPUS",
        Some("WORKSPACE_CONTAINER_CPUS"),
        is_cpus,
    ),
    key(
        "SPILLWAY_WORKSPACE_CONTAINER_MEMORY",
        Some("WORKSPACE_CONTAINER_MEMORY"),
        is_memory,
    ),
    key(
        "SPILLWAY_WORKSPACE_CONTAINER_PIDS",
        Some("WORKSPACE_CONTAINER_PIDS"),
        |v| is_count(v) && v.parse() != Ok(0u32),
    ),
    key(TRUSTED_REPOS, None, |v| names(v).all(is_repository)),
    key(AGENT_CPUS, None, is_cpus),
    key(WORKSPACE_CPUS, None, is_cpus),
    key(WORKSPACE_MEMORY, None, is_memory),
    key(AGENT_MEMORY, None, is_memory),
    key(AGENT_PIDS, None, |v| is_count(v) && v.parse() != Ok(0u32)),
    key(GATEWAY_IMAGE, None, |v| {
        ImageRef::new(v).is_ok_and(|image| image.is_pinned())
    }),
];

/// Settings of the same file that only the setup scripts read.
const OF_THE_SCRIPTS: [&str; 7] = [
    "SPILLWAY_HTTPS_REDIRECT",
    "SPILLWAY_RUNQ_RUNNER_HOST",
    "SPILLWAY_RUNQ_RUNNER_HOSTKEY",
    "SPILLWAY_RUNQ_RUNNER_USER",
    "SPILLWAY_TS_TAG_DEV",
    "SPILLWAY_TS_TAG_ORCHESTRATOR",
    "SPILLWAY_TS_TAG_RUNNER",
];

/// Whether the file could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Read(PathBuf),
    Unreadable(PathBuf, String),
    /// Neither file exists: the environment is not set up.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub kind: Kind,
    pub source: Source,
    values: BTreeMap<&'static str, String>,
    /// Keys whose value was refused.
    invalid: Vec<&'static str>,
    /// What is wrong in the file, without repeating its values.
    pub problems: Vec<String>,
    /// Old names in use, with the new ones.
    pub deprecated: Vec<(&'static str, &'static str)>,
    /// Names of Spillway's that nothing reads: a typing mistake, or a later version's. Only
    /// `environment.check` says so.
    pub unknown: Vec<String>,
}

impl Settings {
    /// The remote file wins whenever it exists, readable or not: otherwise an agent could
    /// replace the root-owned settings by a file in its home.
    pub fn load(machine: &Machine) -> Self {
        let remote = machine.path(REMOTE_FILE);
        let (kind, file) = if may_exist(&remote) {
            (Kind::Remote, remote)
        } else {
            match machine.in_home(LOCAL_FILE).filter(|f| may_exist(f)) {
                Some(local) => (Kind::Local, local),
                None => return Self::empty(Kind::Local, Source::Missing),
            }
        };
        let text = read_bounded(&file, MAX_FILE_BYTES).and_then(|bytes| {
            String::from_utf8(bytes).map_err(|_| io::Error::other("not valid UTF-8"))
        });
        match text {
            Ok(text) => Self::parse(kind, file, &text),
            Err(e) => Self::empty(kind, Source::Unreadable(file, e.to_string())),
        }
    }

    #[cfg(test)]
    pub fn from_text(kind: Kind, text: &str) -> Self {
        Self::parse(kind, "/conf".into(), text)
    }

    fn empty(kind: Kind, source: Source) -> Self {
        Self {
            kind,
            source,
            values: BTreeMap::new(),
            invalid: Vec::new(),
            problems: Vec::new(),
            deprecated: Vec::new(),
            unknown: Vec::new(),
        }
    }

    pub(crate) fn parse(kind: Kind, file: PathBuf, text: &str) -> Self {
        let mut settings = Self::empty(kind, Source::Read(file));
        let mut problems = Vec::new();
        // The last line of a key wins.
        let mut lines: BTreeMap<&str, &str> = BTreeMap::new();
        for (at, line) in text.lines().enumerate() {
            let line = line.trim_end();
            if line.is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            match line.split_once('=') {
                Some((name, value)) if is_key(name) => {
                    lines.insert(name, value);
                }
                _ => problems.push(format!("line {} is not KEY=VALUE", at + 1)),
            }
        }
        settings.unknown = lines
            .keys()
            .filter(|name| name.starts_with("SPILLWAY_"))
            .filter(|name| !OF_THE_SCRIPTS.contains(name) && KEYS.iter().all(|k| k.name != **name))
            .take(MAX_PROBLEMS)
            .map(|name| (*name).to_string())
            .collect();
        for key in KEYS {
            let old = key.old.and_then(|old| Some((old, *lines.get(old)?)));
            if let Some((old, _)) = old {
                settings.deprecated.push((old, key.name));
            }
            let new = lines.get(key.name).map(|value| (key.name, *value));
            let Some((name, value)) = new.or(old) else {
                continue;
            };
            let value = unquote(value);
            if (key.valid)(value) {
                settings.values.insert(key.name, value.to_string());
            } else {
                settings.invalid.push(key.name);
                problems.push(format!("invalid value of {name}"));
            }
        }
        for (max, ceiling) in [
            (MAX_WORKSPACES, MAX_WORKSPACES_CEILING),
            (MAX_RUNS, MAX_RUNS_CEILING),
        ] {
            let (limit, highest) = (settings.count(max), settings.count(ceiling));
            if kind == Kind::Remote && limit > highest {
                problems.push(format!("{max} ({limit}) is above {ceiling} ({highest})"));
            }
        }
        let sensei = |roles: Vec<Role>| roles.contains(&Role::Sensei);
        if kind == Kind::Remote && settings.roles().is_some_and(sensei) {
            problems.push(format!("{ROLES}: sensei is the local environment only"));
        }
        if problems.len() > MAX_PROBLEMS {
            let more = problems.len() - MAX_PROBLEMS;
            problems.truncate(MAX_PROBLEMS);
            problems.push(format!("and {more} more"));
        }
        settings.problems = problems;
        settings
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Whether the key is there with a refused value.
    pub fn is_invalid(&self, key: &str) -> bool {
        self.invalid.contains(&key)
    }

    /// A limit or a duration, or its default when it is missing or invalid.
    pub fn count(&self, key: &str) -> u32 {
        let default = match key {
            MAX_RUNS => 1,
            METRICS_RETENTION_DAYS => 30,
            HOOK_TIMEOUT => 300,
            HOOK_TIMEOUT_MAX => 1800,
            _ => 4,
        };
        self.get(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// The port the proxy of this environment serves: 443 on a remote one.
    pub fn proxy_port(&self) -> u16 {
        match self.kind {
            Kind::Remote => 443,
            Kind::Local => self
                .get(PROXY_PORT)
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_PROXY_PORT),
        }
    }

    /// The URL the proxy serves `host` at. The port is left out when it is the scheme's own.
    pub fn url(&self, host: &str) -> String {
        match (self.kind, self.proxy_port()) {
            (Kind::Remote, _) => format!("https://{host}"),
            (Kind::Local, 80) => format!("http://{host}"),
            (Kind::Local, port) => format!("http://{host}:{port}"),
        }
    }

    /// `None`: not declared.
    pub fn roles(&self) -> Option<Vec<Role>> {
        parse_roles(self.get(ROLES)?)
    }

    /// Whether the environment has the role. One that declares no role may have it: diagnostics
    /// look at it rather than hide a failure.
    pub fn may_have_role(&self, role: Role) -> bool {
        self.roles().is_none_or(|roles| roles.contains(&role))
    }

    /// Whether the operator trusts the repository, given by its [`identity`]. It is the repository
    /// that is trusted, not a folder: another one cloned under the same name is not. A list that
    /// cannot be read trusts nothing, and so does a clone whose repository cannot be told.
    pub fn trusts(&self, repository: Option<&str>) -> bool {
        repository.is_some_and(|repo| self.trusted().iter().any(|t| t.eq_ignore_ascii_case(repo)))
    }

    /// The repositories of the list, as written; none when it cannot be read.
    pub fn trusted(&self) -> Vec<&str> {
        self.get(TRUSTED_REPOS)
            .map_or_else(Vec::new, |list| names(list).collect())
    }

    /// `None` when the value is invalid: what the updater does then is not known here.
    pub fn auto_update(&self) -> Option<AutoUpdate> {
        match self.get(AUTO_UPDATE) {
            Some(value) => parse_auto_update(value),
            None if self.invalid.contains(&AUTO_UPDATE) => None,
            None => Some(AutoUpdate::Patch),
        }
    }

    /// The settings the environment needs and does not have (missing or invalid).
    pub fn missing(&self, needed: &[&'static str]) -> Vec<&'static str> {
        needed
            .iter()
            .copied()
            .filter(|key| self.get(key).is_none())
            // The domain of a local environment is always `localhost`.
            .filter(|key| self.kind == Kind::Remote || *key != DEV_DOMAIN)
            .collect()
    }

    /// Where the projects are: `None` without a home folder.
    pub fn projects_root(&self, machine: &Machine) -> Option<PathBuf> {
        match self.get(ROOT) {
            Some(root) => Some(PathBuf::from(root)),
            None => machine.in_home("spillway"),
        }
    }

    /// The state of the run queue of this runner, for the account whose home folder is given.
    pub fn queue(&self, machine: &Machine, home: &Path) -> PathBuf {
        match self.get(RUNQ_HOME) {
            Some(queue) => machine.path(queue.trim_start_matches('/')),
            None => home.join("runq"),
        }
    }

    /// Whether the role is declared: unlike [`Self::may_have_role`], no role is not enough.
    pub fn declares(&self, role: Role) -> bool {
        self.roles().is_some_and(|roles| roles.contains(&role))
    }

    /// What to print on stderr before a command that uses the settings.
    pub fn log_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        match &self.source {
            Source::Missing => {}
            Source::Unreadable(file, why) => {
                lines.push(format!("warning: cannot read {}: {why}", file.display()));
            }
            Source::Read(file) => {
                for problem in &self.problems {
                    lines.push(format!("warning: {}: {problem}", file.display()));
                }
                if !self.deprecated.is_empty() {
                    lines.push(format!(
                        "warning: {}: deprecated names: {}",
                        file.display(),
                        self.deprecated_names()
                    ));
                }
            }
        }
        lines
    }

    pub fn deprecated_names(&self) -> String {
        let names: Vec<_> = self
            .deprecated
            .iter()
            .map(|(old, new)| format!("{old} (now {new})"))
            .collect();
        names.join(", ")
    }
}

/// Whether `value` would be accepted for `key`.
pub fn is_valid(key: &str, value: &str) -> bool {
    KEYS.iter().any(|k| k.name == key && (k.valid)(value))
}

/// The text of a settings file with `key` set to `value`: its lines, under the new or the old
/// name, are replaced by one. Every other line is kept.
pub fn with_value(text: &str, key: &str, value: &str) -> String {
    let old = KEYS.iter().find(|k| k.name == key).and_then(|k| k.old);
    let mut lines: Vec<String> = Vec::new();
    let mut written = false;
    for line in text.lines() {
        let name = line.split_once('=').map(|(name, _)| name);
        if name.is_some_and(|n| n == key || Some(n) == old) {
            if !written {
                lines.push(format!("{key}={value}"));
                written = true;
            }
        } else {
            lines.push(line.to_string());
        }
    }
    if !written {
        lines.push(format!("{key}={value}"));
    }
    lines.join("\n") + "\n"
}

/// The text of a settings file without `key`, under the new or the old name.
pub fn without(text: &str, key: &str) -> String {
    let old = KEYS.iter().find(|k| k.name == key).and_then(|k| k.old);
    let kept = text.lines().filter(|line| {
        let name = line.split_once('=').map(|(name, _)| name);
        !name.is_some_and(|n| n == key || Some(n) == old)
    });
    kept.map(|line| format!("{line}\n")).collect()
}

/// The file of a local environment.
pub fn local_file(machine: &Machine) -> Option<PathBuf> {
    machine.in_home(LOCAL_FILE)
}

fn is_port(value: &str) -> bool {
    is_digits(value) && value.parse::<u16>().is_ok_and(|port| port > 0)
}

fn is_key(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// One pair of surrounding double quotes is removed, as the Bash tools do.
fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
}

fn is_domain(value: &str) -> bool {
    value.len() <= 253 && value.contains('.') && value.split('.').all(is_dns_label)
}

/// The operator's name ends up in Git identities.
fn is_person(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= 200
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | '"'))
}

fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_count(value: &str) -> bool {
    is_digits(value) && value.parse::<u32>().is_ok()
}

/// Seconds, a day at most.
fn is_timeout(value: &str) -> bool {
    is_digits(value) && value.parse().is_ok_and(|s: u32| (1..=86_400).contains(&s))
}

fn is_cpus(value: &str) -> bool {
    let (whole, part) = value.split_once('.').unwrap_or((value, "0"));
    whole.len() <= 4
        && is_digits(whole)
        && is_digits(part)
        && value.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

fn is_memory(value: &str) -> bool {
    value
        .strip_suffix(['k', 'm', 'g'])
        .is_some_and(|n| n.len() <= 9 && is_digits(n) && !n.starts_with('0'))
}

fn is_root_path(value: &str) -> bool {
    value.starts_with('/')
        && !value.contains("..")
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
}

fn parse_auto_update(value: &str) -> Option<AutoUpdate> {
    AutoUpdate::ALL.into_iter().find(|m| m.as_str() == value)
}

/// `github.com/owner/repo`: what [`identity`] gives, in any case.
fn is_repository(text: &str) -> bool {
    identity(&format!("https://{text}")).is_some_and(|id| id == text.to_ascii_lowercase())
}

fn names(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').map(str::trim)
}

/// `dev,runner`: at least one role, each named once.
fn parse_roles(value: &str) -> Option<Vec<Role>> {
    let mut roles = Vec::new();
    for name in value.split(',') {
        let role = Role::ALL.into_iter().find(|r| r.as_str() == name.trim())?;
        if roles.contains(&role) {
            return None;
        }
        roles.push(role);
    }
    Some(roles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Settings {
        Settings::parse(Kind::Remote, "/conf".into(), text)
    }

    #[test]
    fn a_complete_file_is_read_without_a_word() {
        let s = parse(
            "# comment\n\nSPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.com\n\
             SPILLWAY_OPERATOR=Jane Doe\nSPILLWAY_MAX_WORKSPACES=3\nSPILLWAY_ROLES=dev,runner\n\
             SPILLWAY_AUTO_UPDATE=off\nSPILLWAY_LATER=x\n",
        );
        assert_eq!(s.get(ENV_NAME), Some("dev-server-1"));
        assert_eq!(s.get(OPERATOR), Some("Jane Doe"));
        assert_eq!(s.count(MAX_WORKSPACES), 3);
        assert_eq!(s.roles(), Some(vec![Role::Dev, Role::Runner]));
        assert_eq!(s.auto_update(), Some(AutoUpdate::Off));
        assert!(s.missing(&[ENV_NAME, DEV_DOMAIN, OPERATOR]).is_empty());
        assert_eq!(s.log_lines(), Vec::<String>::new());
        assert_eq!(s.unknown, ["SPILLWAY_LATER"]);
        // Neither the setup scripts' settings nor another program's.
        let s = parse("SPILLWAY_HTTPS_REDIRECT=on\nSPILLWAY_TS_TAG_DEV=tag:dev\nOTHER=x\n");
        assert_eq!(s.unknown, Vec::<String>::new());
    }

    #[test]
    fn old_names_work_with_one_warning() {
        let s = parse("ENV_NAME=dev-1\nMAX_WORKSPACES=2\nSPILLWAY_OPERATOR=Jane Doe\n");
        assert_eq!(s.get(ENV_NAME), Some("dev-1"));
        assert_eq!(s.count(MAX_WORKSPACES), 2);
        assert_eq!(
            s.log_lines(),
            [
                "warning: /conf: deprecated names: ENV_NAME (now SPILLWAY_ENV_NAME), \
              MAX_WORKSPACES (now SPILLWAY_MAX_WORKSPACES)"
            ]
        );
    }

    #[test]
    fn every_prefixed_key_accepts_exactly_its_old_name() {
        for key in KEYS {
            assert!(key.name.starts_with("SPILLWAY_"));
            if let Some(old) = key.old {
                assert_eq!(format!("SPILLWAY_{old}"), key.name);
            }
        }
    }

    #[test]
    fn the_new_name_wins_whatever_the_order() {
        for text in [
            "ENV_NAME=old\nSPILLWAY_ENV_NAME=new\n",
            "SPILLWAY_ENV_NAME=new\nENV_NAME=old\n",
        ] {
            let s = parse(text);
            assert_eq!(s.get(ENV_NAME), Some("new"));
            assert_eq!(s.deprecated.len(), 1);
        }
        // Even invalid: falling back to the old one would hide the mistake.
        let s = parse("ENV_NAME=old\nSPILLWAY_ENV_NAME=Not Valid\n");
        assert_eq!(s.get(ENV_NAME), None);
        assert_eq!(s.problems, ["invalid value of SPILLWAY_ENV_NAME"]);
    }

    #[test]
    fn the_last_line_of_a_key_wins_and_quotes_are_removed() {
        let s = parse("SPILLWAY_OPERATOR=A\nSPILLWAY_OPERATOR=\"Jane Doe\"\r\n");
        assert_eq!(s.get(OPERATOR), Some("Jane Doe"));
    }

    #[test]
    fn values_are_data_never_code() {
        for value in ["$(id)", "`id`", "a;b", "${HOME}", ""] {
            let s = parse(&format!("SPILLWAY_ENV_NAME={value}\n"));
            assert_eq!(s.get(ENV_NAME), None, "{value}");
            assert!(!s.problems.join("").contains("id)"), "value repeated");
        }
        let s = parse("export SPILLWAY_ENV_NAME=dev-1\njunk\n SPILLWAY_ENV_NAME=dev-1\n");
        assert_eq!(s.get(ENV_NAME), None);
        assert_eq!(s.problems.len(), 3, "{:?}", s.problems);
        assert_eq!(s.problems[1], "line 2 is not KEY=VALUE");
    }

    #[test]
    fn limits_have_defaults_and_ceilings() {
        let s = parse("");
        assert_eq!(s.count(MAX_WORKSPACES), 4);
        assert_eq!(s.count(MAX_WORKSPACES_CEILING), 4);
        assert_eq!(s.count(MAX_RUNS), 1);
        assert_eq!(s.count(MAX_RUNS_CEILING), 4);
        assert_eq!(s.auto_update(), Some(AutoUpdate::Patch));
        assert!(s.problems.is_empty());

        let s = parse("MAX_WORKSPACES=lots\nMAX_RUNS=99999999999\nAUTO_UPDATE=yes\n");
        assert_eq!((s.count(MAX_WORKSPACES), s.count(MAX_RUNS)), (4, 1));
        assert_eq!(s.auto_update(), None);
        assert_eq!(s.problems.len(), 3);

        // Zero is a decision, not a mistake.
        assert_eq!(parse("MAX_WORKSPACES=0\n").count(MAX_WORKSPACES), 0);
        let s = parse("SPILLWAY_MAX_WORKSPACES=5\n");
        assert_eq!(
            s.problems,
            ["SPILLWAY_MAX_WORKSPACES (5) is above SPILLWAY_MAX_WORKSPACES_CEILING (4)"]
        );
    }

    #[test]
    fn hook_time_limits_have_defaults_and_bounds() {
        let s = parse("");
        assert_eq!(
            (s.count(HOOK_TIMEOUT), s.count(HOOK_TIMEOUT_MAX)),
            (300, 1800)
        );
        let s = parse("SPILLWAY_HOOK_TIMEOUT_SECONDS=60\nSPILLWAY_HOOK_TIMEOUT_MAX_SECONDS=3600\n");
        assert_eq!(
            (s.count(HOOK_TIMEOUT), s.count(HOOK_TIMEOUT_MAX)),
            (60, 3600)
        );
        for bad in ["0", "86401", "-1", "5m"] {
            assert!(!is_valid(HOOK_TIMEOUT, bad), "{bad}");
            assert!(!is_valid(HOOK_TIMEOUT_MAX, bad), "{bad}");
        }
    }

    #[test]
    fn each_kind_of_value_is_checked() {
        /// The rule, values it accepts, values it refuses.
        type Case<'a> = (fn(&str) -> bool, &'a [&'a str], &'a [&'a str]);
        let cases: [Case; 7] = [
            (
                is_domain,
                &["dev.example.com"],
                &["localhost", "a..b", ".a.b", "a_b.c", "a.b/", "A.b"],
            ),
            (is_person, &["Zoé d'Arc"], &["", " ", "a<b", "a\u{1b}b"]),
            (
                is_cpus,
                &["1", "0.5", "16"],
                &["0", "0.0", "1.", ".5", "-1", "1e3"],
            ),
            (is_memory, &["512m", "1g"], &["0m", "512", "m", "1t", "+1m"]),
            (
                is_root_path,
                &["/srv/spillway"],
                &["srv", "/a/../b", "/a b"],
            ),
            (
                |v| parse_roles(v).is_some(),
                &["dev", "dev, runner", "sensei,dev,runner,orchestrator"],
                &["", "dev,", "admin", "dev,dev"],
            ),
            (
                is_count,
                &["0", "12"],
                &["", "-1", "+1", "1.5", "4294967296"],
            ),
        ];
        for (valid, good, bad) in cases {
            for v in good {
                assert!(valid(v), "{v}");
            }
            for v in bad {
                assert!(!valid(v), "{v}");
            }
        }
    }

    #[test]
    fn problems_are_bounded() {
        assert_eq!(
            parse(&"junk\n".repeat(500)).problems.len(),
            MAX_PROBLEMS + 1
        );
    }

    #[test]
    fn a_local_environment_needs_no_domain() {
        let s = Settings::parse(Kind::Local, "/conf".into(), "SPILLWAY_ENV_NAME=laptop\n");
        assert_eq!(s.missing(&[ENV_NAME, DEV_DOMAIN, OPERATOR]), [OPERATOR]);
    }

    #[test]
    fn urls_carry_the_local_port_unless_it_is_80() {
        let local = |text| Settings::parse(Kind::Local, "/conf".into(), text);
        assert_eq!(local("").url("a.localhost"), "http://a.localhost:8880");
        let s = local("SPILLWAY_PROXY_PORT=80\n");
        assert_eq!(s.url("a.localhost"), "http://a.localhost");
        let s = local("SPILLWAY_PROXY_PORT=9000\n");
        assert_eq!(s.url("a.localhost"), "http://a.localhost:9000");
        for bad in ["0", "65536", "-1", "80a"] {
            assert!(!is_valid(PROXY_PORT, bad), "{bad}");
        }
        // The port is a local matter.
        let s = parse("SPILLWAY_PROXY_PORT=9000\nSPILLWAY_ROLES=dev,sensei\n");
        assert_eq!(s.url("a.example.com"), "https://a.example.com");
        assert_eq!(
            s.problems,
            ["SPILLWAY_ROLES: sensei is the local environment only"]
        );
    }

    #[test]
    fn a_value_is_replaced_under_both_names() {
        let text = "# mine\nMAX_WORKSPACES=2\nX=1\nSPILLWAY_MAX_WORKSPACES=3\n";
        assert_eq!(
            with_value(text, MAX_WORKSPACES, "6"),
            "# mine\nSPILLWAY_MAX_WORKSPACES=6\nX=1\n"
        );
        assert_eq!(with_value("", MAX_RUNS, "2"), "SPILLWAY_MAX_RUNS=2\n");
        assert_eq!(without(text, MAX_WORKSPACES), "# mine\nX=1\n");
    }

    #[test]
    fn the_remote_file_wins_even_when_it_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: dir.path().join("root"),
            home: Some(dir.path().join("home")),
            programs: None,
            uid: Some(1000),
            session: None,
        };
        assert_eq!(Settings::load(&machine).source, Source::Missing);

        let local = machine.in_home(LOCAL_FILE).unwrap();
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        std::fs::write(&local, "SPILLWAY_ENV_NAME=laptop\n").unwrap();
        let s = Settings::load(&machine);
        assert_eq!((s.kind, s.get(ENV_NAME)), (Kind::Local, Some("laptop")));

        // Unreadable: a folder has the name of the file.
        let remote = machine.path(REMOTE_FILE);
        std::fs::create_dir_all(&remote).unwrap();
        let s = Settings::load(&machine);
        assert_eq!((s.kind, s.get(ENV_NAME)), (Kind::Remote, None));
        assert!(matches!(s.source, Source::Unreadable(..)));
        assert_eq!(s.log_lines().len(), 1);

        std::fs::remove_dir(&remote).unwrap();
        std::fs::write(&remote, vec![b'#'; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(matches!(
            Settings::load(&machine).source,
            Source::Unreadable(..)
        ));
        std::fs::write(&remote, b"SPILLWAY_ENV_NAME=\xff\n").unwrap();
        assert!(matches!(
            Settings::load(&machine).source,
            Source::Unreadable(..)
        ));
    }
}
