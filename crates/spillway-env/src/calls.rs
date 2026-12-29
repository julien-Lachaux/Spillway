//! The call journal (`spillway-log`): one line for every call that changes something, written
//! when it ends, whatever its outcome. Reads are not recorded. A journal that cannot be written
//! is a warning, never a failure of the command.
//!
//! Only the arguments listed here are recorded, each checked for its shape: an address, an e-mail
//! or a URL of a repository never is.

use std::time::Instant;

use serde_json::{Map, Value};
use spillway_common::envelope::ContractError;
use spillway_common::request::{Actor, Request};
use spillway_common::secrets::has_credential_shape;
use spillway_log::calls::{self, Call};

use crate::command::Answer;
use crate::machine::Machine;
use crate::repo;
use crate::workspaces::Output;

/// From the home folder of the account.
const USER_JOURNAL: &str = ".local/state/spillway/calls.jsonl";
/// From `/`, for root: it never writes in the home folder of another account.
const ROOT_JOURNAL: &str = "var/lib/spillway/calls.jsonl";
const MAX_VALUE_LEN: usize = 200;

/// The calls that change something or are the operator's only, with the arguments recorded for
/// each. `repo.prepare` and `repo.clone` record the project of their `url`, never the URL.
const RECORDED: [(&str, &[&str]); 29] = [
    ("environment.request-limit", &["max_workspaces", "max_runs"]),
    ("environment.request-update", &["version"]),
    ("environment.request-roles", &["roles"]),
    ("environment.request-runner", &["runner"]),
    ("workspace.up", &["repo", "branch", "base"]),
    ("workspace.down", &["slug", "force"]),
    // Never the brief.
    (
        "agent.start",
        &["slug", "role", "provider", "model", "attempt"],
    ),
    ("agent.stop", &["slug"]),
    ("workspace.tests-start", &["slug", "base"]),
    ("rule.start", &["project", "rule", "base", "commit", "id"]),
    ("worktree.remove", &["path", "force"]),
    ("route.remove", &["address"]),
    ("repo.prepare", &["rotate"]),
    ("repo.clone", &[]),
    ("repo.remove", &["project", "force"]),
    ("repo.move", &["project", "group"]),
    // Never the description, nor the URL of the context.
    ("group.set", &["name"]),
    ("group.sync", &["name"]),
    ("identity.setup", &[]),
    ("project.approve", &["project", "workspace", "fingerprint"]),
    ("trust.add", &["repository"]),
    ("trust.remove", &["repository"]),
    // Never a command, and never the key.
    ("provider.set", &["provider", "dry_run"]),
    ("provider.set-key", &["provider"]),
    ("provider.remove", &["provider"]),
    ("setup", &["name", "port", "runner"]),
    ("install", &["version", "roles"]),
    ("metrics.install", &[]),
    ("self-update", &[]),
];

/// A call in progress. Dropped without [`Pending::finish`] (a panic), it is recorded `internal`.
pub struct Pending<'a> {
    machine: &'a Machine,
    call: Option<Call>,
    start: Instant,
}

/// `None` for a read: there is nothing to record.
pub fn begin<'a>(machine: &'a Machine, request: &Request) -> Option<Pending<'a>> {
    let (_, names) = RECORDED.iter().find(|(c, _)| *c == request.command)?;
    let args: Map<String, Value> = names
        .iter()
        .filter_map(|name| {
            let value = request.args.get(*name)?;
            Some(((*name).to_string(), recorded(name, value)))
        })
        .collect();
    let target = ["slug", "project", "path", "address", "repo", "repository"]
        .iter()
        .find_map(|name| args.get(*name)?.as_str().map(str::to_string))
        .or_else(|| {
            let url = request.args.get("url")?.as_str()?;
            repo::project_of(url)
        })
        .or_else(|| {
            let group = request.command.starts_with("group.");
            group.then(|| args.get("name")?.as_str().map(str::to_string))?
        });
    Some(Pending {
        machine,
        start: Instant::now(),
        call: Some(Call {
            v: 1,
            at: calls::now(),
            actor: request.actor.to_string(),
            command: request.command.clone(),
            target,
            args,
            code: "internal".into(),
            duration_ms: 0,
        }),
    })
}

/// A command of the command line only, which is not a [`Request`].
pub fn begin_local<'a>(
    machine: &'a Machine,
    command: &str,
    actor: Actor,
    args: Map<String, Value>,
) -> Option<Pending<'a>> {
    begin(
        machine,
        &Request {
            command: command.into(),
            actor,
            args,
        },
    )
}

/// [`Pending::finish`], for a call that may be a read.
pub fn end(pending: Option<Pending>, result: Result<Option<&Answer>, &ContractError>) {
    if let Some(pending) = pending {
        pending.finish(result);
    }
}

/// What is kept of one value: a flag, a number, or a short name or path. Anything else, and what
/// looks like a credential, is replaced.
fn recorded(name: &str, value: &Value) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::Array(list) if list.len() <= 8 => list.iter().map(|v| recorded(name, v)).collect(),
        Value::String(text) => {
            let text = match name {
                // A URL may carry a user and a token: its host is enough.
                "address" => host_of(text),
                _ => text,
            };
            // A model is `provider/model@version`, and a local one may name a tag after `:`.
            let plain = |c: char| {
                c.is_ascii_alphanumeric()
                    || "._/+#-".contains(c)
                    || (name == "model" && "@:".contains(c))
            };
            if has_credential_shape(text) {
                "[redacted]".into()
            } else if !text.is_empty() && text.len() <= MAX_VALUE_LEN && text.chars().all(plain) {
                text.into()
            } else {
                "[invalid]".into()
            }
        }
        _ => "[invalid]".into(),
    }
}

fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    host.split(':').next().unwrap_or_default()
}

impl Pending<'_> {
    pub fn finish(mut self, result: Result<Option<&Answer>, &ContractError>) {
        if let Some(call) = &mut self.call {
            match result {
                Ok(answer) => {
                    call.code = "ok".into();
                    // The slug is only known once `up` has chosen it.
                    if let Some(Answer::Workspaces(Output::Workspace(workspace))) = answer {
                        call.target = Some(workspace.slug.clone());
                    }
                }
                Err(error) => {
                    call.code = error.code.as_str().into();
                    let slug = error.details.get("target").and_then(|t| t["slug"].as_str());
                    if let Some(slug) = slug {
                        call.target = Some(slug.into());
                    }
                }
            }
        }
        self.write();
    }

    /// The service runs every few minutes: a run that found nothing to do is not a line.
    pub fn discard(mut self) {
        self.call = None;
    }

    fn write(&mut self) {
        let Some(mut call) = self.call.take() else {
            return;
        };
        call.duration_ms = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let (path, folder_mode) = if self.machine.is_root() {
            (Some(self.machine.path(ROOT_JOURNAL)), 0o755)
        } else {
            (self.machine.in_home(USER_JOURNAL), 0o700)
        };
        let written = match path {
            Some(path) => calls::append(&path, &call, folder_mode).map_err(|e| e.to_string()),
            None => Err("the home folder cannot be found (HOME)".into()),
        };
        if let Err(why) = written {
            crate::log(&format!(
                "warning: this call is not in the call journal: {why}"
            ));
        }
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_command_is_recorded_or_a_read() {
        const READS: [&str; 32] = [
            "provider.show",
            "trust.list",
            "project.review",
            "version",
            "environment.info",
            "environment.check",
            "environment.stats",
            "environment.history",
            "repo.list",
            "repo.check",
            "group.list",
            "identity.show",
            "identity.export",
            "identity.status",
            "journal.export",
            "run.list",
            "run.output",
            "workspace.list",
            "workspace.show",
            "workspace.stats",
            "workspace.logs",
            "worktree.list",
            "route.list",
            "agent.show",
            "agent.logs",
            "workspace.changes",
            "provider.check",
            "project.definition",
            "project.run-settings",
            "project.refs",
            "rule.show",
            "workspace.tests-show",
        ];
        for command in crate::command::all() {
            let recorded = RECORDED.iter().any(|(c, _)| *c == command);
            assert_ne!(recorded, READS.contains(&command), "{command}");
        }
    }

    #[test]
    fn only_plain_values_are_kept() {
        let token = "ghp_0123456789abcdefABCD";
        for (name, value, kept) in [
            ("branch", json!("fix/login"), json!("fix/login")),
            ("branch", json!(token), json!("[redacted]")),
            ("repo", json!("https://u:p@host/a/b"), json!("[redacted]")),
            ("repo", json!("jane@example.com"), json!("[invalid]")),
            ("base", json!("a b"), json!("[invalid]")),
            ("base", json!("a".repeat(201)), json!("[invalid]")),
            ("force", json!(true), json!(true)),
            ("model", json!("acme/one@1"), json!("acme/one@1")),
            ("model", json!("local/one:7b@1"), json!("local/one:7b@1")),
            ("base", json!("a:b"), json!("[invalid]")),
            ("roles", json!(["dev", "runner"]), json!(["dev", "runner"])),
            ("slug", json!({"a": "b"}), json!("[invalid]")),
            (
                "address",
                json!("https://u:p@demo.example.com:8880/x?key=1"),
                json!("demo.example.com"),
            ),
        ] {
            assert_eq!(recorded(name, &value), kept, "{name} {value}");
        }
    }
}
