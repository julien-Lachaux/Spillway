//! What is checked before a project is created or deployed: everything the deployment will need
//! that can be known without changing anything. A repository is created on GitHub only once all of
//! it holds.

use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use spillway_common::request::Actor;
use spillway_routing::plain;

use crate::client::Environment;
use crate::deploy;
use crate::failure::{coded, failed, of, Failure};
use crate::github::{self, Token};
use crate::identity;
use crate::own_key;
use crate::programs::{self, Trouble};
use crate::release;
use crate::transport;

/// An unlocked key answers at once; one that asks for its passphrase leaves the time to type it.
const GIT_LIMIT: Duration = Duration::from_secs(60);
const TOOL_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    /// The programs the workstation runs.
    Tools,
    /// The release the project pins.
    Release,
    /// The operator's own Git access to GitHub, and who signs their commits.
    Git,
    /// What the GitHub App may do.
    Permission,
    /// The environment answers and has room.
    Environment,
}

impl Check {
    pub const ALL: [Self; 5] = [
        Self::Tools,
        Self::Release,
        Self::Git,
        Self::Permission,
        Self::Environment,
    ];
}

/// The repository of the project.
#[derive(Debug, Clone, Copy)]
pub enum Wanted<'a> {
    /// To create, for the linked account when there is no `owner`.
    New {
        owner: Option<&'a str>,
        name: &'a str,
    },
    /// `owner/repo`.
    Existing(&'a str),
}

/// A check that found nothing wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Passed {
    Good,
    /// Good as far as can be known: the rest is seen only when it is tried.
    Unsure,
    /// The repository has Spillway already: this is not used.
    NotNeeded,
}

/// Run one check. Nothing is changed anywhere.
pub fn run(
    check: Check,
    environment: &Environment,
    wanted: Wanted,
    version: &str,
    actor: &Actor,
) -> Result<Passed, Failure> {
    match check {
        Check::Environment => return room(environment, actor),
        Check::Permission => return permission(&deploy::token()?, wanted),
        _ => {}
    }
    if let Wanted::Existing(full) = wanted {
        deploy::full_name(full)?;
        // When GitHub does not say, the check is worth running.
        let adopted = deploy::token().and_then(|t| deploy::adopted(&t, full));
        if adopted.unwrap_or(false) {
            return Ok(Passed::NotNeeded);
        }
    }
    match check {
        Check::Tools => tools(),
        Check::Release => release::published(version).map(|found| {
            if found.signed {
                Passed::Good
            } else {
                Passed::Unsure
            }
        }),
        _ => {
            let full = full_name(wanted)?;
            let passed = git(&full)?;
            identity::check(&full).map(|()| passed)
        }
    }
}

/// All of them; the first that fails stops.
pub fn all(
    environment: &Environment,
    wanted: Wanted,
    version: &str,
    actor: &Actor,
) -> Result<(), Failure> {
    Check::ALL
        .into_iter()
        .try_for_each(|check| run(check, environment, wanted, version, actor).map(drop))
}

fn full_name(wanted: Wanted) -> Result<String, Failure> {
    let (owner, name) = match wanted {
        Wanted::Existing(full) => return deploy::full_name(full).map(String::from),
        Wanted::New { owner, name } => (owner, name),
    };
    let full = match owner {
        Some(owner) => format!("{owner}/{name}"),
        None => format!(
            "{}/{name}",
            github::login(&deploy::token()?).map_err(failed)?
        ),
    };
    deploy::full_name(&full)?;
    Ok(full)
}

/// `git` and `ssh` are the system's; `spillway-project` must be the one released with this client.
fn tools() -> Result<Passed, Failure> {
    let tools = [
        ("git", "git".into(), "--version"),
        ("ssh", transport::ssh_program(), "-V"),
    ];
    for (program, file, version) in tools {
        let mut command = Command::new(file);
        command.arg(version);
        ended(command, TOOL_LIMIT, &|_| {}).map_err(|_| Trouble::Missing.of(program))?;
    }
    programs::find_same_version(programs::PROJECT).map_err(|t| t.of(programs::PROJECT))?;
    Ok(Passed::Good)
}

/// Asked with `git`, as the clone will be, so that the operator's settings count.
fn git(full: &str) -> Result<Passed, Failure> {
    let mut command = Command::new("git");
    command
        .args(["-c", "core.hooksPath=/dev/null", "ls-remote", "--quiet"])
        .args(["--", &format!("git@github.com:{full}.git"), "HEAD"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    let (answer, locked) = own_key::with_git(command, |command, started| {
        ended(command, GIT_LIMIT, started)
    });
    let (good, said) =
        answer.map_err(|why| coded("git_failed", format!("cannot run git: {why}")))?;
    git_answer(good, &said).map_err(|refused| {
        if refused.code != "git_key_refused" {
            return refused;
        }
        locked.map_or_else(
            || own_key::missing().unwrap_or(refused),
            |key| own_key::is_locked(&key),
        )
    })
}

/// GitHub names a repository that is missing or hidden only to an account it has recognised.
fn git_answer(good: bool, said: &str) -> Result<Passed, Failure> {
    if good || said.contains("Repository not found") {
        return Ok(Passed::Good);
    }
    let code = if said.contains("Permission denied (") {
        "git_key_refused"
    } else if said.contains("HOST IDENTIFICATION HAS CHANGED") {
        "git_host_changed"
    } else if said.contains("Host key verification failed") {
        "git_host_unknown"
    } else {
        "git_failed"
    };
    let lines: Vec<_> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    let first = lines.first().copied().unwrap_or("no message");
    let first: String = first.chars().take(200).collect();
    Err(coded(
        code,
        format!(
            "GitHub cannot be reached with your Git access: {}",
            plain(&first)
        ),
    ))
}

fn permission(token: &Token, wanted: Wanted) -> Result<Passed, Failure> {
    let (owner, name) = match wanted {
        Wanted::Existing(full) => return deploy::administered(full).map(|_| Passed::Good),
        Wanted::New { owner, name } => (owner, name),
    };
    let login = github::login(token).map_err(failed)?;
    let owner = owner.unwrap_or(&login);
    let full = format!("{owner}/{name}");
    deploy::full_name(&full)?;
    let installations = github::installations(token).map_err(failed)?;
    let found = installations
        .iter()
        .find(|i| i.account.eq_ignore_ascii_case(owner) && !i.suspended)
        .ok_or_else(|| Failure {
            subject: Some(owner.into()),
            ..coded(
                "app_not_installed",
                format!("the app is not installed on the account {owner}"),
            )
        })?;
    if found.creates == Some(false) {
        return Err(coded(
            "app_cannot_create",
            "the app has no permission 'Repository creation'",
        ));
    }
    let answer = github::get(token, &format!("/repos/{full}")).map_err(failed)?;
    match answer.status {
        404 if found.creates == Some(true) => Ok(Passed::Good),
        404 => Ok(Passed::Unsure),
        200 => Err(Failure {
            subject: Some(full.clone()),
            ..coded(
                "repository_exists",
                format!("the name is already taken: github.com/{full} exists"),
            )
        }),
        _ => Err(failed(answer.why())),
    }
}

fn room(environment: &Environment, actor: &Actor) -> Result<Passed, Failure> {
    let fail = |p| of(&environment.name, &p);
    environment.version().map_err(fail)?;
    let limit = environment.info(actor).map_err(fail)?.limits.max_workspaces;
    let used = environment.workspaces(actor).map_err(fail)?.len();
    if used as u64 >= u64::from(limit) {
        return Err(coded(
            "environment_full",
            format!(
                "{} has no room for the first workspace: {used} of {limit}",
                environment.name
            ),
        ));
    }
    Ok(Passed::Good)
}

/// Whether a program ended well, and what it said on its error output. It has nothing to read.
fn ended(
    mut command: Command,
    limit: Duration,
    started: &dyn Fn(u32),
) -> Result<(bool, String), String> {
    programs::quiet(&mut command);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    started(child.id());
    let stderr = child.stderr.take();
    // Read aside: a program that says a lot must not wait for a full pipe.
    let said = thread::spawn(move || {
        let mut said = Vec::new();
        if let Some(mut stderr) = stderr {
            let _ = std::io::Read::read_to_end(&mut stderr, &mut said);
        }
        String::from_utf8_lossy(&said).into_owned()
    });
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status.success(), said.join().unwrap_or_default())),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                // Not waited for further: a program it started may hold the pipe.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("no answer within {} s", limit.as_secs()));
            }
        }
    }
}

/// The public key this account most likely shows to GitHub, to be added there by hand. Never a
/// private one: only `.pub` files are opened.
pub fn public_key(home: &Path) -> Option<String> {
    ["id_ed25519.pub", "id_ecdsa.pub", "id_rsa.pub"]
        .iter()
        .find_map(|name| {
            let file = home.join(".ssh").join(name);
            let meta = std::fs::metadata(&file).ok()?;
            if !meta.is_file() || meta.len() > 16 * 1024 {
                return None;
            }
            public_line(&std::fs::read_to_string(&file).ok()?)
        })
}

/// The one public key that `text` holds, and nothing else.
pub(crate) fn public_line(text: &str) -> Option<String> {
    let line = text.trim();
    let kind = line.starts_with("ssh-") || line.starts_with("ecdsa-");
    (kind && line.lines().count() == 1).then(|| plain(line))
}

/// Add the host keys GitHub publishes to the known hosts of this account. They are read over
/// HTTPS, from GitHub itself; what the file holds already stays.
pub fn trust_github(token: &Token, home: &Path) -> Result<(), Failure> {
    let answer = github::get(token, "/meta").map_err(failed)?;
    let keys: Vec<&str> = answer.body["ssh_keys"]
        .as_array()
        .filter(|_| answer.status == 200)
        .map(|all| all.iter().filter_map(|k| k.as_str()).collect())
        .unwrap_or_default();
    if keys.is_empty() || !keys.iter().all(|k| is_host_key(k)) {
        return Err(failed("GitHub does not give its host keys"));
    }
    know_github(&home.join(".ssh"), &keys)
        .map_err(|e| failed(format!("cannot write the known hosts: {e}")))
}

/// A type and a key in base64, and nothing more.
fn is_host_key(text: &str) -> bool {
    text.split_once(' ').is_some_and(|(kind, key)| {
        let kind_ok = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        let key_ok = |b: u8| b.is_ascii_alphanumeric() || b"+/=".contains(&b);
        !key.is_empty()
            && (kind.starts_with("ssh-") || kind.starts_with("ecdsa-"))
            && kind.bytes().all(kind_ok)
            && key.bytes().all(key_ok)
    })
}

fn know_github(folder: &Path, keys: &[&str]) -> std::io::Result<()> {
    let file = folder.join("known_hosts");
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    let held = match std::fs::read(&file) {
        Ok(held) => held,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let mut lines = String::new();
    if held.last().is_some_and(|last| *last != b'\n') {
        lines.push('\n');
    }
    for key in keys {
        lines += &format!("github.com {key}\n");
    }
    let mut options = std::fs::File::options();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&file)?, lines.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_hosts_are_added_to_and_only_with_keys() {
        for bad in [
            "",
            "ssh-ed25519",
            "ssh-ed25519 ",
            "ssh-ed25519 AAAA x",
            "ssh-ed25519 AA\nevil ssh-rsa AA",
            "@cert-authority AAAA",
        ] {
            assert!(!is_host_key(bad), "{bad:?}");
        }
        assert!(is_host_key("ecdsa-sha2-nistp256 AAAA+/="));
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".ssh");
        know_github(&folder, &["ssh-ed25519 AAAA"]).unwrap();
        let file = folder.join("known_hosts");
        let first = "github.com ssh-ed25519 AAAA\n";
        assert_eq!(std::fs::read_to_string(&file).unwrap(), first);
        std::fs::write(&file, "other ssh-rsa BBBB").unwrap();
        know_github(&folder, &["ssh-ed25519 AAAA"]).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("other ssh-rsa BBBB\n{first}")
        );
    }

    #[test]
    fn what_git_says_tells_a_refused_key_from_a_missing_repository() {
        let code = |said: &str| git_answer(false, said).map_err(|f| f.code);
        assert_eq!(git_answer(true, "").ok(), Some(Passed::Good));
        let missing = "ERROR: Repository not found.\nfatal: Could not read from remote repository.";
        assert_eq!(code(missing), Ok(Passed::Good));
        for (said, expected) in [
            (
                "git@github.com: Permission denied (publickey).\nfatal: Could not read",
                "git_key_refused",
            ),
            (
                "No ED25519 host key is known\nHost key verification failed.",
                "git_host_unknown",
            ),
            (
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\n\
                 Host key verification failed.",
                "git_host_changed",
            ),
            (
                "ssh: connect to host github.com port 22: Permission denied",
                "git_failed",
            ),
            ("", "git_failed"),
        ] {
            assert_eq!(code(said), Err(expected.into()), "{said}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_does_not_end_is_stopped() {
        let run = |script: &str, limit| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            ended(command, Duration::from_millis(limit), &|_| {})
        };
        assert_eq!(run("echo no >&2; exit 3", 5000), Ok((false, "no\n".into())));
        assert!(run("exec sleep 20", 100).unwrap_err().contains("no answer"));
        assert!(ended(Command::new("/nonexistent"), TOOL_LIMIT, &|_| {}).is_err());
    }

    #[test]
    fn only_a_public_key_is_offered() {
        let home = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            std::fs::create_dir_all(home.path().join(".ssh")).unwrap();
            std::fs::write(home.path().join(".ssh").join(name), text).unwrap();
        };
        assert_eq!(public_key(home.path()), None);
        write("id_ed25519", "ssh-ed25519 PRIVATE");
        write("id_ed25519.pub", "-----BEGIN OPENSSH PRIVATE KEY-----\nx\n");
        assert_eq!(public_key(home.path()), None);
        write("id_rsa.pub", "ssh-rsa AAAA me@here\n");
        assert_eq!(
            public_key(home.path()).as_deref(),
            Some("ssh-rsa AAAA me@here")
        );
    }
}
