//! Adding an environment: the host key the machine presents is recorded aside, and pinned only
//! once its fingerprint is confirmed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use spillway_common::envelope::VersionInfo;
use spillway_routing::plain;

use crate::client::{self, Problem};
use crate::environments::{self, Entry, Named};
use crate::failure::{coded, failed, usage, Failure};
use crate::programs;
use crate::transport::{self, Ended, Pin, Program, Target, Verb};

/// Where an address leads once the `ssh` configuration has completed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub user: String,
    pub server: String,
    pub port: String,
}

/// What a machine presents before it is added.
pub struct Offered {
    pub resolved: Resolved,
    pub fingerprint: String,
    pub version: VersionInfo,
}

/// The fingerprint of the one key of a known hosts file.
fn fingerprint(file: &Path) -> Option<String> {
    let mut command = Command::new("ssh-keygen");
    programs::quiet(&mut command);
    let output = command.arg("-l").arg("-f").arg(file).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let mut lines = text.lines();
    let found = lines.next()?.split_whitespace().nth(1)?;
    (output.status.success() && lines.next().is_none() && found.starts_with("SHA256:"))
        .then(|| plain(found))
}

/// What `ssh -G` prints: one option per line, its name in lowercase.
fn resolved_in(text: &str) -> Option<Resolved> {
    let value = |name: &str| {
        text.lines()
            .filter_map(|line| line.trim_end().split_once(' '))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| plain(value))
    };
    Some(Resolved {
        user: value("user")?,
        server: value("hostname")?,
        port: value("port")?,
    })
}

/// Ask `ssh` itself, without connecting.
fn resolve(address: &str) -> Result<Resolved, Failure> {
    let mut command = Command::new("ssh");
    programs::quiet(&mut command);
    let output = command
        .args(["-G", "--", address])
        .stdin(Stdio::null())
        .output()
        .map_err(|why| {
            coded(
                "ssh_missing",
                format!("cannot start ssh on this workstation: {why}"),
            )
        })?;
    output
        .status
        .success()
        .then(|| resolved_in(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
        .ok_or_else(|| {
            let said = String::from_utf8_lossy(&output.stderr);
            let last = said.lines().rfind(|l| !l.trim().is_empty());
            coded(
                "ssh_config",
                format!(
                    "ssh cannot tell where this address leads: {}",
                    plain(last.unwrap_or("no message"))
                ),
            )
        })
}

/// Why no version came back: a machine that answered is not an unreachable one.
fn cause(ended: &Ended) -> (&'static str, &'static str) {
    let said = |text: &str| ended.errors.contains(text);
    match ended.status {
        // The status of ssh itself.
        Some(255) if said("Permission denied (") || said("Too many authentication failures") => (
            "ssh_key_refused",
            "the machine answered and refused the SSH key",
        ),
        Some(255) if said("Could not resolve hostname") => {
            ("server_unknown", "no machine has this name")
        }
        Some(255) | None => ("unreachable", "unreachable"),
        // The status of a shell that does not find the program.
        Some(127) => (
            "spillway_env_missing",
            "the machine answered, without a spillway-env for this account",
        ),
        _ if said("unknown command: version") => (
            "legacy_spillway_env",
            "the machine answered with the spillway-env from before the binaries",
        ),
        _ => (
            "unexpected_answer",
            "the machine answered something else than its version",
        ),
    }
}

fn version_of(name: &str, target: &Target) -> Result<VersionInfo, Failure> {
    // One status for all of them on the command line: no environment to talk to.
    let refusal = |code: &str, why: String| Failure {
        status: Problem::Unreachable(String::new()).exit_status(),
        ..coded(code, format!("{name}: {why}"))
    };
    let ended = transport::call(
        target,
        Program::Env,
        Verb::Version,
        None,
        client::VERSION_LIMIT,
        |_| {},
    )
    .map_err(|why| refusal("unreachable", format!("unreachable: {why}")))?;
    client::version_in(&ended, Program::Env).ok_or_else(|| {
        let (code, why) = cause(&ended);
        refusal(code, format!("{why}: {}", ended.no_result()))
    })
}

fn taken(name: &str) -> Failure {
    Failure {
        code: "name_taken".into(),
        ..failed(format!("an environment named '{name}' is already known"))
    }
}

fn is_taken(list: &[Entry], name: &str) -> bool {
    list.iter()
        .any(|e| matches!(e, Entry::Named(n) if n.name == name))
}

/// A host key recorded but not confirmed: erased when dropped.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Connect to the machine and record the key it presents, in a file of this call only.
fn learn(folder: &Path, name: &str, address: &str) -> Result<(Aside, Offered), Failure> {
    static CALLS: AtomicU32 = AtomicU32::new(0);
    environments::check_name(name).map_err(usage)?;
    environments::check_address(address).map_err(usage)?;
    if is_taken(&environments::read(folder).map_err(failed)?, name) {
        return Err(taken(name));
    }
    let resolved = resolve(address)?;
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let file = environments::key_file(folder, name);
    let aside = Aside(file.with_file_name(format!(".{name}.{}.{call}", std::process::id())));
    environments::write_private(&aside.0, "").map_err(failed)?;
    let target = Target::Remote {
        address: address.into(),
        pin: Pin {
            name: name.into(),
            file: aside.0.clone(),
            learn: true,
        },
        key: None,
    };
    let version = version_of(name, &target)?;
    let fingerprint = fingerprint(&aside.0)
        .ok_or_else(|| failed("cannot read the host key of the machine: nothing was added"))?;
    let offered = Offered {
        resolved,
        fingerprint,
        version,
    };
    Ok((aside, offered))
}

/// The test of the connection: what the machine presents, and nothing kept.
pub fn probe(folder: &Path, name: &str, address: &str) -> Result<Offered, Failure> {
    learn(folder, name, address).map(|(_, offered)| offered)
}

/// Add the environment if `confirm` accepts what the machine presents: the key of that fingerprint
/// gets pinned.
pub fn add(
    folder: &Path,
    name: &str,
    address: &str,
    confirm: impl FnOnce(&Offered) -> Result<(), Failure>,
) -> Result<(Named, Offered), Failure> {
    let (aside, offered) = learn(folder, name, address)?;
    confirm(&offered)?;
    let named = Named {
        name: name.into(),
        address: address.into(),
        fingerprint: offered.fingerprint.clone(),
    };
    let mut raced = false;
    environments::update(folder, |list| {
        if is_taken(list, name) {
            raced = true;
            return Err(String::new());
        }
        std::fs::rename(&aside.0, environments::key_file(folder, name))
            .map_err(|e| format!("cannot keep the key: {e}"))?;
        // The same destination without a name is now this entry.
        list.retain(|e| !matches!(e, Entry::Destination(d) if d == address));
        list.push(Entry::Named(named.clone()));
        Ok(())
    })
    .map_err(|why| if raced { taken(name) } else { failed(why) })?;
    client::forget(name);
    Ok((named, offered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_that_answered_is_told_from_an_unreachable_one() {
        for (status, errors, code) in [
            (
                Some(255),
                "agent@dev-1: Permission denied (publickey).",
                "ssh_key_refused",
            ),
            (
                Some(255),
                "Received disconnect from 192.0.2.1 port 22:2: Too many authentication failures\n\
                 Disconnected from 192.0.2.1 port 22",
                "ssh_key_refused",
            ),
            (
                Some(255),
                "ssh: Could not resolve hostname dev-1: Name or service not known",
                "server_unknown",
            ),
            (
                Some(255),
                "ssh: connect to host dev-1 port 22: Connection refused",
                "unreachable",
            ),
            (None, "", "unreachable"),
            (
                Some(127),
                "bash: line 1: spillway-env: command not found",
                "spillway_env_missing",
            ),
            (
                Some(1),
                "[spillway-env] ERROR: unknown command: version (up, down, ls, stats)",
                "legacy_spillway_env",
            ),
            (Some(0), "", "unexpected_answer"),
            (
                Some(1),
                "Permission denied (os error 13)",
                "unexpected_answer",
            ),
        ] {
            let ended = Ended {
                status,
                last: None,
                said: String::new(),
                errors: errors.into(),
            };
            assert_eq!(cause(&ended).0, code, "{status:?} {errors}");
        }
    }

    #[test]
    fn the_target_is_read_from_what_ssh_would_use() {
        let text =
            "host dev-1\nuser agent\nhostname 192.0.2.1\r\nport 2222\nuserknownhostsfile a\n";
        assert_eq!(
            resolved_in(text),
            Some(Resolved {
                user: "agent".into(),
                server: "192.0.2.1".into(),
                port: "2222".into()
            })
        );
        assert_eq!(resolved_in("hostname dev-1\n"), None);
    }
}
