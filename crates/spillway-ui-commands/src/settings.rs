//! The settings of the interface, on the workstation only: `ui.toml`, next to the list of
//! environments.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spillway::environments::write_private;
use spillway_ui_data::{Notifications, Overrides, Thresholds};

use crate::CommandError;

const FILE: &str = "ui.toml";
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    /// The `g` then letter shortcuts (WCAG 2.1.4).
    pub shortcuts_enabled: bool,
    pub thresholds: Thresholds,
    /// Written only when there is one, so that a client without it still reads the file.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub environment_thresholds: Overrides,
    /// Keys the operator chose, by action: `go:<screen>` (the letter after `g`) or a name.
    pub shortcuts: BTreeMap<String, String>,
    /// Not written while untouched: the file stays readable by a client without it.
    #[serde(skip_serializing_if = "Welcome::untouched")]
    pub welcome: Welcome,
    /// Not written while untouched, like `welcome`.
    #[serde(skip_serializing_if = "Defaults::untouched")]
    pub defaults: Defaults,
    /// Same.
    #[serde(skip_serializing_if = "Notifications::untouched")]
    pub notifications: Notifications,
    #[serde(skip_serializing_if = "Approvals::untouched")]
    pub approvals: Approvals,
}

/// What the operator prefers for what comes next. Empty: the workstation, and the first
/// environment with room.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Defaults {
    /// The environment whose service is the orchestrator of a new project.
    pub orchestrator: String,
    /// The environment a new task runs on.
    pub execution: String,
}

impl Defaults {
    fn untouched(&self) -> bool {
        *self == Self::default()
    }

    /// An environment left the list: nothing points at its name any more.
    pub(crate) fn forget(&mut self, name: &str) -> bool {
        let before = self.clone();
        for chosen in [&mut self.orchestrator, &mut self.execution] {
            if chosen == name {
                chosen.clear();
            }
        }
        *self != before
    }
}

/// How what only the operator decides is sent to a remote environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Approvals {
    /// The key comes from `ssh-agent`, where every program of the account can use it: off unless
    /// chosen, the passphrase is asked instead.
    pub ssh_agent: bool,
    /// Only written by hand: another account than `spillway-operator`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Only written by hand: another key than `~/.ssh/spillway_operator`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<PathBuf>,
}

impl Approvals {
    fn untouched(&self) -> bool {
        *self == Self::default()
    }
}

/// Where the operator is with the first launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Welcome {
    /// Finished with it: it no longer opens at launch.
    pub closed: bool,
    /// Steps put off: they can be resumed.
    pub skipped: BTreeSet<WelcomeStep>,
    /// Where it was left, to open there at the next start. Not written once finished, so that a
    /// client without it still reads the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<WelcomeStep>,
}

impl Welcome {
    fn untouched(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum WelcomeStep {
    Environment,
    Github,
    Project,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts_enabled: true,
            thresholds: Thresholds::default(),
            environment_thresholds: Overrides::new(),
            shortcuts: BTreeMap::new(),
            welcome: Welcome::default(),
            defaults: Defaults::default(),
            notifications: Notifications::default(),
            approvals: Approvals::default(),
        }
    }
}

/// The actions with a key of their own, outside `g`. `workspace-new` left the view: a file written
/// before still has its key.
const ACTIONS: [&str; 5] = [
    "palette",
    "task-new",
    "workspace-new",
    "help",
    "context-help",
];
const MAX_KEYS: usize = 32;
const MAX_ENVIRONMENTS: usize = 256;

/// What the view may save. A key is used once among the letters after `g`, and once among the
/// actions, where `g` is taken.
pub(crate) fn check(settings: &Settings) -> Result<(), &'static str> {
    let Thresholds { cpu, memory } = settings.thresholds;
    if ![cpu, memory].iter().all(|t| (1..=100).contains(t)) {
        return Err("a threshold is from 1 to 100 percent");
    }
    let own = &settings.environment_thresholds;
    let percent = |t: Option<u64>| t.is_none_or(|t| (1..=100).contains(&t));
    if own.len() > MAX_ENVIRONMENTS
        || !own
            .iter()
            .all(|(name, o)| (1..=64).contains(&name.len()) && percent(o.cpu) && percent(o.memory))
    {
        return Err("a threshold is from 1 to 100 percent");
    }
    let Defaults {
        orchestrator,
        execution,
    } = &settings.defaults;
    if [orchestrator, execution].iter().any(|n| n.len() > 64) {
        return Err("not the name of an environment");
    }
    if settings.shortcuts.len() > MAX_KEYS {
        return Err("too many shortcuts");
    }
    let mut used = BTreeSet::new();
    for (action, key) in &settings.shortcuts {
        let screen = action.strip_prefix("go:");
        let known = match screen {
            Some(name) => {
                (1..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase())
            }
            None => ACTIONS.contains(&action.as_str()),
        };
        let allowed = match key.as_bytes() {
            [b] if screen.is_some() => b.is_ascii_lowercase(),
            [b] => (b.is_ascii_lowercase() && *b != b'g') || matches!(b, b'/' | b'?'),
            _ => false,
        };
        if !known || !allowed {
            return Err("an unknown action, or a key that cannot be used");
        }
        if !used.insert((screen.is_some(), key.as_str())) {
            return Err("a key is used twice");
        }
    }
    Ok(())
}

fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

fn refused(why: impl std::fmt::Display) -> CommandError {
    CommandError::new("local_data", format!("cannot use {FILE}: {why}"))
}

/// A missing file gives the defaults; an unreadable one is an error, never silently ignored.
pub(crate) fn load(folder: &Path) -> Result<Settings, CommandError> {
    let path = path(folder);
    match fs::metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(refused(e)),
        Ok(meta) if !meta.is_file() || meta.len() > MAX_BYTES => {
            return Err(refused("not a file of a reasonable size"))
        }
        Ok(_) => {}
    }
    let text = fs::read_to_string(path).map_err(refused)?;
    toml::from_str(&text).map_err(|e| refused(e.message()))
}

pub(crate) fn save(folder: &Path, settings: &Settings) -> Result<(), CommandError> {
    let text = toml::to_string(settings).map_err(refused)?;
    write_private(&path(folder), &text).map_err(refused)
}
