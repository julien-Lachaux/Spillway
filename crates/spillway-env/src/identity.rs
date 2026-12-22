//! The `identity.*` commands. Every commit names the operator, Spillway Agent and the model; the
//! e-mail address comes from the Git configuration, per forge. Addresses are written to files and
//! never returned, logged or repeated in an error.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::identity::{Emails, Identity, IdentityStatus, IdentityVariables};
use spillway_common::request::{is_model_id, Request};

use crate::command::{row, Answer};
use crate::machine::Machine;
use crate::process::{self, Finished};
use crate::settings::{self, Settings};

const GIT_LIMIT: Duration = Duration::from_secs(10);
const MAX_EMAIL_LEN: usize = 254;
const FORGES: [&str; 2] = ["github", "gitlab"];
/// Remote URLs of each forge: the aliases of `repo.prepare` and plain URLs. In these patterns
/// `*` stops at "/" and `/**` spans the rest of the path.
const PATTERNS: [(&str, &str); 6] = [
    ("github", "git@github-*:*/**"),
    ("github", "git@github.com:*/**"),
    ("github", "https://github.com/**"),
    ("gitlab", "git@gitlab-*:*/**"),
    ("gitlab", "git@gitlab.com:*/**"),
    ("gitlab", "https://gitlab.com/**"),
];

pub async fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<Answer, ContractError> {
    match request.command.as_str() {
        "identity.show" => {
            let identity = identity(settings, request)?;
            Ok(Answer::Other {
                text: row("NAME", &identity.name),
                json: json!(identity),
            })
        }
        "identity.export" => {
            let identity = identity(settings, request)?;
            Ok(Answer::Other {
                text: export_line(&identity.env),
                json: json!(identity),
            })
        }
        "identity.status" => {
            request.allow_args(&[])?;
            status(machine, settings).await.map(status_answer)
        }
        "identity.setup" => {
            request.allow_args(&["emails"])?;
            setup(machine, request.args.get("emails")).await?;
            status(machine, settings).await.map(status_answer)
        }
        other => Err(ContractError::new(
            ErrorCode::Internal,
            format!("{other} has no implementation"),
        )),
    }
}

/// The identity of `model`, or of the operator with `human`.
fn identity(settings: &Settings, request: &Request) -> Result<Identity, ContractError> {
    request.allow_args(&["model", "human"])?;
    let human = match request.args.get("human") {
        None => false,
        Some(Value::Bool(human)) => *human,
        Some(_) => return Err(ContractError::invalid("`human` must be true or false")),
    };
    let label = match (request.args.get("model"), human) {
        (None, true) => "human",
        (Some(Value::String(id)), false) if is_model_id(id) => id,
        (Some(_), false) => {
            return Err(ContractError::invalid(
                "invalid model id: expected provider/model@version",
            ))
        }
        _ => {
            return Err(ContractError::invalid(
                "give either a model (provider/model@version) or human",
            ))
        }
    };
    let Some(operator) = settings.get(settings::OPERATOR) else {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "SPILLWAY_OPERATOR is missing or invalid in environment.conf: set it to the \
             operator's name, e.g. Jane Doe",
        )
        .detail("missing", vec![settings::OPERATOR]));
    };
    let name = format!("{operator} via Spillway Agent ({label})");
    Ok(Identity {
        env: IdentityVariables {
            git_author_name: name.clone(),
            git_committer_name: name.clone(),
            spillway_model: label.into(),
        },
        name,
    })
}

/// One word for a POSIX shell, whatever it holds.
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn export_line(env: &IdentityVariables) -> String {
    format!(
        "export GIT_AUTHOR_NAME={} GIT_COMMITTER_NAME={} SPILLWAY_MODEL={}\n",
        quote(&env.git_author_name),
        quote(&env.git_committer_name),
        quote(&env.spillway_model)
    )
}

fn status_answer(status: IdentityStatus) -> Answer {
    let set = |yes| if yes { "set" } else { "(not set)" };
    Answer::Other {
        text: [
            row("OPERATOR", set(status.operator_set)),
            row("USE CONFIG ONLY", set(status.use_config_only)),
            row("GITHUB E-MAIL", set(status.emails.github)),
            row("GITLAB E-MAIL", set(status.emails.gitlab)),
        ]
        .concat(),
        json: json!(status),
    }
}

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

struct Git<'a> {
    machine: &'a Machine,
    program: PathBuf,
    /// Where the per-forge files are.
    folder: PathBuf,
}

impl<'a> Git<'a> {
    fn new(machine: &'a Machine) -> Result<Self, ContractError> {
        match (machine.program("git"), machine.in_home(".config/git")) {
            (Some(program), Some(folder)) => Ok(Self {
                machine,
                program,
                folder,
            }),
            _ => Err(failure("Git or the home folder cannot be found")),
        }
    }

    async fn run(&self, args: &[&str]) -> Result<Finished, ContractError> {
        process::run(self.machine, &self.program, args, GIT_LIMIT)
            .await
            .map_err(|why| failure(format!("git: {why}")))
    }

    fn file(&self, forge: &str) -> Result<String, ContractError> {
        self.folder
            .join(format!("{forge}.gitconfig"))
            .into_os_string()
            .into_string()
            .map_err(|_| failure("the home folder has an unusual name"))
    }
}

pub async fn status(
    machine: &Machine,
    settings: &Settings,
) -> Result<IdentityStatus, ContractError> {
    let git = Git::new(machine)?;
    let only = [
        "config",
        "--global",
        "--type=bool",
        "--get",
        "user.useConfigOnly",
    ];
    let use_config_only = git.run(&only).await?.stdout.trim() == "true";
    let mut emails = [false; 2];
    for (set, forge) in emails.iter_mut().zip(FORGES) {
        let file = git.file(forge)?;
        let args = ["config", "--file", &file, "--get", "user.email"];
        *set = !git.run(&args).await?.stdout.trim().is_empty();
    }
    Ok(IdentityStatus {
        operator_set: settings.get(settings::OPERATOR).is_some(),
        use_config_only,
        emails: Emails {
            github: emails[0],
            gitlab: emails[1],
        },
    })
}

/// `[A-Za-z0-9._+-]+@[A-Za-z0-9.-]+`: nothing that could add a line to a Git configuration.
fn is_email(value: &str) -> bool {
    let plain = |c: char, more: &str| c.is_ascii_alphanumeric() || more.contains(c);
    value.len() <= MAX_EMAIL_LEN
        && value.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.is_empty()
                && local.chars().all(|c| plain(c, "._+-"))
                && domain.chars().all(|c| plain(c, ".-"))
        })
}

async fn setup(machine: &Machine, emails: Option<&Value>) -> Result<(), ContractError> {
    let fields = emails.and_then(Value::as_object).ok_or_else(|| {
        ContractError::invalid("`emails` must give the github and gitlab addresses")
    })?;
    if fields.keys().any(|k| !FORGES.contains(&k.as_str())) {
        return Err(ContractError::invalid("`emails` holds an unknown forge"));
    }
    let mut checked = Vec::new();
    for forge in FORGES {
        let address = fields
            .get(forge)
            .and_then(Value::as_str)
            .filter(|a| is_email(a))
            .ok_or_else(|| {
                ContractError::invalid(format!("the {forge} e-mail address is missing or invalid"))
            })?;
        checked.push((forge, address));
    }
    let git = Git::new(machine)?;
    let cannot_write = |e: std::io::Error| failure(format!("cannot write the Git files: {e}"));
    crate::repo::files::private_folder(&git.folder).map_err(cannot_write)?;
    for (forge, address) in checked {
        let text =
            format!("# Managed by spillway-env identity setup\n[user]\n\temail = {address}\n");
        let file = git.folder.join(format!("{forge}.gitconfig"));
        crate::repo::files::write_private(&file, text.as_bytes()).map_err(cannot_write)?;
    }

    let global = |done: Finished, allowed: &[i32]| match done.code {
        Some(code) if allowed.contains(&code) => Ok(()),
        _ => Err(failure("git cannot change the global configuration")),
    };
    let only = ["config", "--global", "user.useConfigOnly", "true"];
    global(git.run(&only).await?, &[0])?;
    for key in ["user.name", "user.email"] {
        // 5: there was nothing to remove.
        let done = git.run(&["config", "--global", "--unset-all", key]).await?;
        global(done, &[0, 5])?;
    }
    for (forge, pattern) in PATTERNS {
        let key = format!("includeIf.hasconfig:remote.*.url:{pattern}.path");
        let file = git.file(forge)?;
        let args = ["config", "--global", "--replace-all", &key, &file];
        global(git.run(&args).await?, &[0])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked() {
        for good in [
            "1+jane@users.noreply.github.com",
            "spillway-agent@example.com",
        ] {
            assert!(is_email(good), "{good}");
        }
        for bad in [
            "",
            "a",
            "@b.c",
            "a@",
            "a@b\n[core]",
            "a b@c.d",
            "a@b@c",
            "a;x@b.c",
            &"a".repeat(300),
        ] {
            assert!(!is_email(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_quoted_value_is_one_shell_word() {
        assert_eq!(quote("Zoé d'Arc $(id)"), "'Zoé d'\\''Arc $(id)'");
    }
}
