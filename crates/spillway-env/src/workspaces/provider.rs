//! The providers of agents of this environment, and `provider.check`.
//!
//! The command that runs a provider's agent is configuration of the environment, never of a
//! request or a project: `providers.toml`, beside the settings file (root's on a remote
//! environment).

use std::collections::BTreeMap;
use std::future::{poll_fn, Future};
use std::io;
use std::path::{Path, PathBuf};
use std::task::Poll;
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
/// Below the time an orchestrator or a client waits for the whole answer: a provider that hangs is
/// one that does not respond, not an environment that cannot be reached.
const TEST_LIMIT: Duration = Duration::from_secs(40);

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    /// The argv of an agent session. A whole argument `{model}`, `{role}` or `{instructions}` is
    /// replaced.
    pub command: Vec<String>,
    /// What the program calls a model of the matrix, by the identifier of the matrix. Without it,
    /// the program is given that identifier.
    #[serde(default)]
    pub models: BTreeMap<String, String>,
    /// The argv that exits 0 when the provider answers.
    pub test: Option<Vec<String>>,
    /// The quota of the subscription or free access, in the operator's words: shown, never read.
    pub quota: Option<String>,
    /// The operator's remark about this provider: shown, never read.
    pub note: Option<String>,
    /// How its agents run in a container. Without it, an isolated project cannot use it.
    pub container: Option<Contained>,
}

impl Provider {
    /// What `{model}` is replaced with.
    pub fn model<'a>(&'a self, id: &'a str) -> &'a str {
        self.models.get(id).map_or(id, String::as_str)
    }
}

/// It may end up on a command line: no space, no leading dash.
pub fn is_model(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._:/-@".contains(c);
    text.len() <= 128
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text.chars().all(plain)
}

pub const MAX_SHOWN_CHARS: usize = 200;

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
    /// The argv in the container, with the same replacements.
    pub command: Vec<String>,
    /// The variable that gives the agent the content of `key_file`.
    pub key: Option<String>,
    pub key_file: Option<PathBuf>,
}

/// The argument that becomes the path of a file: the instructions of the agent.
const INSTRUCTIONS: &str = "{instructions}";

/// The argv of a session, its placeholders replaced. `instructions` is the path of the file as the
/// program sees it.
pub fn arguments(command: &[String], model: &str, role: &str, instructions: &str) -> Vec<String> {
    let replaced = |argument: &String| match argument.as_str() {
        "{model}" => model.into(),
        "{role}" => role.into(),
        INSTRUCTIONS => instructions.into(),
        other => other.into(),
    };
    command.iter().map(replaced).collect()
}

/// What the program reads on its standard input: the brief, after the instructions when its command
/// does not ask for their file. An agent is never started without them.
pub fn input(command: &[String], instructions: &str, brief: &str) -> String {
    if command.iter().any(|argument| argument == INSTRUCTIONS) {
        return brief.into();
    }
    format!("{instructions}\n# Your task\n\n{brief}")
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

/// The file of the providers; `None` when the home folder of the account is not known.
pub fn path(machine: &Machine, kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::Remote => Some(machine.path(REMOTE_FILE)),
        Kind::Local => machine.in_home(LOCAL_FILE),
    }
}

/// The text of the file, empty when there is none.
pub fn read(path: &Path) -> Result<String, ContractError> {
    match read_bounded(path, MAX_FILE_BYTES) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| invalid_file(path, "not UTF-8")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(invalid_file(path, &e.to_string())),
    }
}

/// The configured providers; none without a file.
pub fn load(machine: &Machine, kind: Kind) -> Result<BTreeMap<String, Provider>, ContractError> {
    let Some(path) = path(machine, kind) else {
        return Ok(BTreeMap::new());
    };
    parse(&read(&path)?).map_err(|why| invalid_file(&path, why))
}

/// What the text of the file says, or why it cannot be used. The parser's message may quote the
/// file: only the fact is reported.
pub fn parse(text: &str) -> Result<BTreeMap<String, Provider>, &'static str> {
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err("above 64 KiB");
    }
    let file: File =
        toml::from_str(text).map_err(|_| "not the expected TOML of [providers.<name>]")?;
    let empty = |argv: &Vec<String>| argv.first().is_none_or(|p| p.is_empty());
    for provider in file.providers.values() {
        let container = provider.container.as_ref();
        if empty(&provider.command)
            || provider.test.as_ref().is_some_and(empty)
            || container.is_some_and(|c| empty(&c.command))
        {
            return Err("a command has no program");
        }
        if !provider.models.values().all(|name| is_model(name)) {
            return Err("a name in `models` is not one of a model");
        }
        let name = |key: &String| {
            key.starts_with(|c: char| c.is_ascii_uppercase())
                && key
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        };
        let whole = container.is_none_or(|c| match (&c.key, &c.key_file) {
            (None, None) => true,
            (Some(key), Some(file)) => name(key) && file.is_absolute(),
            _ => false,
        });
        if !whole {
            return Err(
                "`key` is the name of a variable and `key_file` an absolute path, together",
            );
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

/// `only`: with `test`, the one provider whose test command runs. The tests run side by side.
pub(super) async fn check(
    context: &Context<'_>,
    test: bool,
    only: Option<&str>,
) -> Result<Output, ContractError> {
    let all = load(context.machine, context.settings.kind)?;
    let asked = |name: &String| test && only.is_none_or(|only| only == name);
    let states = all
        .iter()
        .map(|(name, provider)| state(context.machine, name, provider, asked(name)));
    let providers = together(states).await;
    Ok(Output::Providers { providers })
}

async fn state(machine: &Machine, name: &str, provider: &Provider, test: bool) -> ProviderState {
    let mut responds = None;
    if let Some(argv) = provider.test.as_ref().filter(|_| test) {
        let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        responds = Some(match program(machine, &argv[0]) {
            Some(path) => process::run(machine, &path, &args, TEST_LIMIT)
                .await
                .is_ok_and(|done| done.code == Some(0)),
            None => false,
        });
    }
    ProviderState {
        provider: name.into(),
        configured: program(machine, &provider.command[0]).is_some(),
        responds,
        quota: provider.quota.as_deref().and_then(shown),
        note: provider.note.as_deref().and_then(shown),
    }
}

/// The results of `all` in their order, each one going on while the others wait.
async fn together<T>(all: impl Iterator<Item = impl Future<Output = T>>) -> Vec<T> {
    let mut all: Vec<_> = all.map(|one| (Box::pin(one), None)).collect();
    poll_fn(|cx| {
        for (one, done) in all.iter_mut().filter(|(_, done)| done.is_none()) {
            if let Poll::Ready(result) = one.as_mut().poll(cx) {
                *done = Some(result);
            }
        }
        if all.iter().any(|(_, done)| done.is_none()) {
            return Poll::Pending;
        }
        Poll::Ready(all.iter_mut().filter_map(|(_, done)| done.take()).collect())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_instructions_are_given_once_in_a_file_or_before_the_brief() {
        let command = |last: &str| ["agent", "{model}", "{role}", last].map(String::from);
        let asks = command("{instructions}");
        assert_eq!(
            arguments(&asks, "m", "fixer", "/a b/i"),
            ["agent", "m", "fixer", "/a b/i"]
        );
        assert_eq!(input(&asks, "Rules.\n", "Do it."), "Do it.");
        // Only a whole argument is replaced.
        let does_not = command("x={instructions}");
        assert_eq!(
            arguments(&does_not, "m", "fixer", "/i")[3],
            "x={instructions}"
        );
        assert_eq!(
            input(&does_not, "Rules.\n", "Do it."),
            "Rules.\n\n# Your task\n\nDo it."
        );
    }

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
