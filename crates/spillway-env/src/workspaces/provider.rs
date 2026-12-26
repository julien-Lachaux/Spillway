//! The providers of agents of this environment, and `provider.check`.
//!
//! The command that runs a provider's agent is configuration of the environment, never of a
//! request or a project: `providers.toml`, beside the settings file (root's on a remote
//! environment).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;

use super::{Context, Output};
use crate::machine::{read_bounded, Machine};
use crate::process;

const REMOTE_FILE: &str = "etc/spillway/providers.toml";
const LOCAL_FILE: &str = ".config/spillway/providers.toml";
const MAX_FILE_BYTES: u64 = 64 * 1024;
const TEST_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    /// The argv of an agent session. A whole argument `{model}` or `{role}` is replaced.
    pub command: Vec<String>,
    /// The argv that exits 0 when the provider answers.
    pub test: Option<Vec<String>>,
    /// The quota of the subscription or free access, in the operator's words: shown, never read.
    pub quota: Option<String>,
    /// The operator's remark about this provider: shown, never read.
    pub note: Option<String>,
    /// How its agents run in a container. Without it, an isolated project cannot use it.
    pub container: Option<Contained>,
}

const MAX_SHOWN_CHARS: usize = 200;

/// One line of bounded length: a display text never blocks the file it is in.
fn shown(text: &str) -> Option<String> {
    let line: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_SHOWN_CHARS)
        .collect();
    Some(line.trim().to_string()).filter(|l| !l.is_empty())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contained {
    /// The file or the folder of the program, on the environment. The container sees it at
    /// `/agent`, read-only.
    pub program: PathBuf,
    /// The argv in the container. A whole argument `{model}` or `{role}` is replaced.
    pub command: Vec<String>,
    /// The variable that gives the agent the content of `key_file`.
    pub key: Option<String>,
    pub key_file: Option<PathBuf>,
}

/// The argv of a session, its placeholders replaced.
pub fn arguments(command: &[String], model: &str, role: &str) -> Vec<String> {
    let replaced = |argument: &String| match argument.as_str() {
        "{model}" => model.into(),
        "{role}" => role.into(),
        other => other.into(),
    };
    command.iter().map(replaced).collect()
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    providers: BTreeMap<String, Provider>,
}

fn invalid_file(path: &Path, why: &str) -> ContractError {
    ContractError::new(
        ErrorCode::NotConfigured,
        format!("cannot use {}: {why}", path.display()),
    )
}

/// The configured providers; none without a file.
pub fn load(machine: &Machine, kind: Kind) -> Result<BTreeMap<String, Provider>, ContractError> {
    let path = match kind {
        Kind::Remote => Some(machine.path(REMOTE_FILE)),
        Kind::Local => machine.in_home(LOCAL_FILE),
    };
    let Some(path) = path else {
        return Ok(BTreeMap::new());
    };
    let bytes = match read_bounded(&path, MAX_FILE_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(invalid_file(&path, &e.to_string())),
    };
    let text = String::from_utf8(bytes).map_err(|_| invalid_file(&path, "not UTF-8"))?;
    // The parser's message may quote the file: only the fact is reported.
    let file: File = toml::from_str(&text)
        .map_err(|_| invalid_file(&path, "not the expected TOML of [providers.<name>]"))?;
    let empty = |argv: &Vec<String>| argv.first().is_none_or(|p| p.is_empty());
    if file
        .providers
        .values()
        .any(|p| empty(&p.command) || p.test.as_ref().is_some_and(empty))
    {
        return Err(invalid_file(&path, "a command has no program"));
    }
    for contained in file.providers.values().filter_map(|p| p.container.as_ref()) {
        if empty(&contained.command) {
            return Err(invalid_file(&path, "a command has no program"));
        }
        let name = |key: &String| {
            key.starts_with(|c: char| c.is_ascii_uppercase())
                && key
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        };
        let whole = match (&contained.key, &contained.key_file) {
            (None, None) => true,
            (Some(key), Some(file)) => name(key) && file.is_absolute(),
            _ => false,
        };
        if !whole {
            return Err(invalid_file(
                &path,
                "`key` is the name of a variable and `key_file` an absolute path, together",
            ));
        }
    }
    Ok(file.providers)
}

/// An absolute path, or a name looked for where programs are; never relative to a folder.
pub fn program(machine: &Machine, name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    let found = if path.is_absolute() {
        Some(path.to_path_buf())
    } else if name.contains(['/', '\\']) {
        None
    } else {
        machine.program(name)
    };
    found.filter(|p| p.is_file())
}

#[derive(Debug, Serialize)]
pub struct ProviderState {
    pub provider: String,
    pub configured: bool,
    /// `null`: not tested.
    pub responds: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `only`: with `test`, the one provider whose test command runs.
pub async fn check(
    context: &Context<'_>,
    test: bool,
    only: Option<&str>,
) -> Result<Output, ContractError> {
    let mut providers = Vec::new();
    for (name, provider) in load(context.machine, context.settings.kind)? {
        let configured = program(context.machine, &provider.command[0]).is_some();
        let mut responds = None;
        let asked = test && only.is_none_or(|only| only == name);
        if let Some(argv) = provider.test.as_ref().filter(|_| asked) {
            let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
            responds = Some(match program(context.machine, &argv[0]) {
                Some(path) => process::run(context.machine, &path, &args, TEST_LIMIT)
                    .await
                    .is_ok_and(|done| done.code == Some(0)),
                None => false,
            });
        }
        providers.push(ProviderState {
            provider: name,
            configured,
            responds,
            quota: provider.quota.as_deref().and_then(shown),
            note: provider.note.as_deref().and_then(shown),
        });
    }
    Ok(Output::Providers { providers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shown_text_is_one_bounded_line() {
        assert_eq!(shown("  40 a minute\u{1b}\n"), Some("40 a minute".into()));
        assert_eq!(shown("\n  "), None);
        assert_eq!(
            shown(&"é".repeat(300)).map(|q| q.chars().count()),
            Some(200)
        );
    }
}
