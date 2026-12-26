//! One call to the `spillway-env` of an environment: directly for the local one, over SSH for a
//! remote one, and the same for `spillway-orchestrator`. The remote command line is one of four constants, so nothing crosses the remote
//! shell (contract, section 2). What comes back is untrusted: bounded in size and time.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use spillway_routing::plain;

use crate::environments::key_alias;
use crate::programs;

/// Time to open the connection before the environment is declared unreachable.
const CONNECT_SECONDS: u32 = 10;
/// The longest a call may take and still be a reading.
const SHORT_CALL: Duration = Duration::from_secs(60);
/// One line, hence one result.
const MAX_LINE_BYTES: u64 = 16 * 1024 * 1024;
/// Everything read during one call.
const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;
/// Debug builds only, for the tests: a shorter time limit, in milliseconds.
const TIME_LIMIT_SEAM: &str = "SPILLWAY_TEST_SSH_LIMIT_MS";
const MAX_ERROR_CHARS: usize = 200;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The host key a connection must present.
pub struct Pin {
    pub name: String,
    pub file: PathBuf,
    /// Only while adding: record the key of an unknown machine, to show it.
    pub learn: bool,
}

pub enum Target {
    Local,
    Remote {
        address: String,
        pin: Pin,
        /// The private key to present, instead of those of the account.
        key: Option<PathBuf>,
    },
}

/// Lend nothing of the workstation to an environment, whatever the `ssh` configuration says: no
/// agent, no display, no forwarded port, no terminal. Goes before the other arguments.
pub const NOTHING_LENT: [&str; 5] = ["-a", "-x", "-T", "-o", "ClearAllForwardings=yes"];

/// `-o` options of every connection: nothing forwarded or run here, and no connection opened
/// earlier is reused, which would skip the check of the host key.
pub const OWN_CONNECTION: [&str; 5] = [
    "ForwardAgent=no",
    "ForwardX11=no",
    "PermitLocalCommand=no",
    "ControlMaster=no",
    "ControlPath=none",
];

/// The `-o` options that make `ssh` accept one host key only.
pub fn pinned(file: &Path, name: &str) -> Result<Vec<String>, String> {
    Pin {
        name: name.into(),
        file: file.into(),
        learn: false,
    }
    .options()
}

/// A file as the value of an `ssh` option.
fn quoted(file: &Path) -> Result<String, String> {
    file.to_str()
        // `%` is expanded by ssh, `"` ends the value.
        .filter(|f| !f.contains(['%', '"', '$']))
        .map(|f| format!("\"{f}\""))
        .ok_or_else(|| "the configuration folder has a name ssh cannot take".into())
}

/// The `-o` options that present this key and none of those an agent holds.
fn key_options(key: &Path) -> Result<[String; 3], String> {
    Ok([
        format!("IdentityFile={}", quoted(key)?),
        "IdentitiesOnly=yes".into(),
        "IdentityAgent=none".into(),
    ])
}

impl Pin {
    fn options(&self) -> Result<Vec<String>, String> {
        let file = quoted(&self.file)?;
        let checking = if self.learn { "accept-new" } else { "yes" };
        Ok([
            format!("HostKeyAlias={}", key_alias(&self.name)),
            format!("UserKnownHostsFile={file}"),
            "GlobalKnownHostsFile=/dev/null".into(),
            format!("StrictHostKeyChecking={checking}"),
            "KnownHostsCommand=none".into(),
            "VerifyHostKeyDNS=no".into(),
            "UpdateHostKeys=no".into(),
            "HashKnownHosts=no".into(),
            "CheckHostIP=no".into(),
        ]
        .into())
    }
}

/// The programs a call can talk to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Env,
    /// Orchestrator role only (`specs/spec-orchestrator.md`: a local call, or SSH).
    Orchestrator,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Self::Env => "spillway-env",
            Self::Orchestrator => "spillway-orchestrator",
        }
    }
}

/// The two verbs; with the program, the constant command lines.
#[derive(Clone, Copy)]
pub enum Verb {
    Version,
    Rpc,
}

/// How `ssh` notices that the machine at the other end is gone: seconds between two questions, and
/// how many may stay without an answer. The server answers them whatever the program is doing.
fn alive(limit: Duration) -> [String; 2] {
    // A long call holds through a short cut of the network. A reading is made again soon.
    let (interval, count) = if limit > SHORT_CALL { (15, 4) } else { (5, 3) };
    [
        format!("ServerAliveInterval={interval}"),
        format!("ServerAliveCountMax={count}"),
    ]
}

impl Verb {
    fn name(self) -> &'static str {
        match self {
            Self::Version => "version",
            Self::Rpc => "rpc",
        }
    }
}

fn command(
    target: &Target,
    program: Program,
    verb: Verb,
    limit: Duration,
) -> Result<Command, String> {
    match target {
        Target::Local => {
            let path = programs::find(program.name())
                .map_err(|trouble| trouble.of(program.name()).message)?;
            let mut command = Command::new(path);
            command.arg(verb.name());
            Ok(command)
        }
        Target::Remote { address, pin, key } => {
            let mut options = vec!["BatchMode=yes".into()];
            if let Some(key) = key {
                options.extend(key_options(key)?);
            }
            ssh(address, pin, &options, program, verb, limit)
        }
    }
}

/// The connection of every remote call. `more`: `-o` options that come first, so that they win.
pub(crate) fn ssh(
    address: &str,
    pin: &Pin,
    more: &[String],
    program: Program,
    verb: Verb,
    limit: Duration,
) -> Result<Command, String> {
    let mut options = more.to_vec();
    options.push("PreferredAuthentications=publickey".into());
    options.extend(OWN_CONNECTION.map(String::from));
    options.push(format!("ConnectTimeout={CONNECT_SECONDS}"));
    options.extend(alive(limit));
    options.extend(pin.options()?);
    let mut command = Command::new("ssh");
    // From the desktop application, `ssh` must not open a console window at each call.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    command.args(NOTHING_LENT);
    for option in options {
        command.arg("-o").arg(option);
    }
    command
        .arg("--")
        .arg(address)
        .args([program.name(), verb.name()]);
    Ok(command)
}

/// The `ssh` Git reaches a named environment with: its confirmed key, by key only.
pub fn git_ssh(pin: &Pin) -> Result<String, String> {
    let mut command = String::from("ssh");
    for word in NOTHING_LENT {
        command += &format!(" {word}");
    }
    let mut options = vec!["BatchMode=yes".to_string()];
    options.extend(pin.options()?);
    for option in options {
        // Git gives the line to a shell.
        command += &format!(" -o '{}'", option.replace('\'', "'\\''"));
    }
    Ok(command)
}

/// How a call ended.
pub struct Ended {
    /// `None`: killed by a signal.
    pub status: Option<i32>,
    /// The last non-empty line of the standard output.
    pub last: Option<String>,
    /// The last line of the standard error, cleaned.
    pub said: String,
    /// All of the standard error, bounded but not cleaned: to recognise a cause, never to show.
    pub errors: String,
}

fn limit_of(given: Duration) -> Duration {
    cfg!(debug_assertions)
        .then(|| std::env::var(TIME_LIMIT_SEAM).ok()?.parse().ok())
        .flatten()
        .map_or(given, Duration::from_millis)
}

/// Run one call. `on_line` sees every line of the output as it arrives. The error says why the
/// environment could not be reached.
pub fn call(
    target: &Target,
    program: Program,
    verb: Verb,
    input: Option<&str>,
    limit: Duration,
    on_line: impl FnMut(&str),
) -> Result<Ended, String> {
    let started = match target {
        Target::Local => program.name(),
        Target::Remote { .. } => "ssh",
    };
    let command = command(target, program, verb, limit)?;
    run(command, started, input, limit, |_| {}, on_line)
}

/// Run one command, called `name` in the messages. `started` gets its process id at once.
pub(crate) fn run(
    mut command: Command,
    name: &str,
    input: Option<&str>,
    limit: Duration,
    started: impl FnOnce(u32),
    mut on_line: impl FnMut(&str),
) -> Result<Ended, String> {
    let limit = limit_of(limit);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {name}: {e}"))?;
    started(child.id());
    let deadline = Instant::now() + limit;
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        stop(&mut child);
        return Err("cannot talk to the program".into());
    };
    // Never waited for either: a long request fills the pipe of a connection that is slow to
    // open. If the program already stopped, its status says why.
    let input = input.map(str::to_string);
    thread::spawn(move || {
        if let Some(input) = input {
            let _ = stdin.write_all(input.as_bytes());
        }
    });
    // Threads that are never waited for: a process started by ssh may keep a pipe open.
    let (lines, output) = mpsc::sync_channel::<Vec<u8>>(64);
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            let read = (&mut reader)
                .take(MAX_LINE_BYTES)
                .read_until(b'\n', &mut line);
            if !matches!(read, Ok(n) if n > 0) || lines.send(line).is_err() {
                break;
            }
        }
    });
    let (errors, said) = mpsc::channel();
    thread::spawn(move || {
        let mut last = String::new();
        let mut all = String::new();
        for line in BufReader::new(stderr.take(64 * 1024)).split(b'\n') {
            let Ok(line) = line else { break };
            let line = String::from_utf8_lossy(&line);
            // ssh ends its own messages with CR LF.
            let line = line.trim_end();
            all.push_str(line);
            all.push('\n');
            if !line.is_empty() {
                last = line.chars().take(MAX_ERROR_CHARS).collect();
            }
        }
        let _ = errors.send((last, all));
    });
    let mut last = None;
    let mut total = 0;
    loop {
        match output.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                total += line.len();
                if total > MAX_TOTAL_BYTES {
                    stop(&mut child);
                    return Err(format!("the answer is larger than {MAX_TOTAL_BYTES} bytes"));
                }
                let Ok(line) = String::from_utf8(line) else {
                    last = None;
                    continue;
                };
                let line = line.trim_end();
                if !line.is_empty() {
                    on_line(line);
                    last = Some(line.to_string());
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                stop(&mut child);
                return Err(format!("no answer within {} s", limit.as_secs()));
            }
        }
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                stop(&mut child);
                return Err(format!("no answer within {} s", limit.as_secs()));
            }
        }
    };
    let (said, errors) = said
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    Ok(Ended {
        status: status.code(),
        last,
        said: plain(&said),
        errors,
    })
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

impl Ended {
    /// Why there is no result.
    pub fn no_result(&self) -> String {
        let status = self
            .status
            .map_or_else(|| "a signal".into(), |code| format!("status {code}"));
        let said = if self.said.is_empty() {
            "no message"
        } else {
            &self.said
        };
        format!("ended with {status} and no result: {said}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(key: Option<PathBuf>) -> Result<Vec<String>, String> {
        let target = Target::Remote {
            address: "agent@dev-1".into(),
            pin: Pin {
                name: "dev-1".into(),
                file: "/c/known_hosts.d/dev-1".into(),
                learn: false,
            },
            key,
        };
        let command = command(&target, Program::Env, Verb::Rpc, SHORT_CALL)?;
        Ok(command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect())
    }

    #[test]
    fn a_dedicated_key_is_the_only_one_presented() {
        let with = arguments(Some("/c/a b/key".into())).unwrap();
        for option in [
            "IdentityFile=\"/c/a b/key\"",
            "IdentitiesOnly=yes",
            "IdentityAgent=none",
            "ServerAliveInterval=5",
        ] {
            assert!(with.iter().any(|a| a == option), "{option}: {with:?}");
        }
        assert_eq!(
            with[with.len() - 4..],
            ["--", "agent@dev-1", "spillway-env", "rpc"]
        );
        let without = arguments(None).unwrap();
        assert!(!without.iter().any(|a| a.starts_with("Identit")));
        // ssh would expand it.
        assert!(arguments(Some("/c/%h/key".into())).is_err());
    }
}
