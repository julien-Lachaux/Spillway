//! Calls to a remote environment under its operator account: what only the operator decides
//! (`project.approve`, `rule.enable`). They use a key of their own, protected by a passphrase.
//!
//! The passphrase is asked by the application, once for a batch, and given to `ssh` alone: `ssh`
//! starts this same program as its `SSH_ASKPASS`, which asks for it on a socket. It is never on
//! disk, in an argument, in the environment of a process or in a message.

use std::fmt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{Map, Value};
use spillway_common::request::{Actor, Request};

use crate::client::{self, Problem};
use crate::environments::{self, Named};
use crate::transport::{self, Pin, Program, Verb};

pub use spillway_common::operator::{is_account_name, DEFAULT_OPERATOR_USER};

/// In the environment of `ssh`: the socket where its helper asks. Nothing secret.
const SOCKET: &str = "SPILLWAY_ASKPASS_SOCKET";
const LIMIT: Duration = Duration::from_secs(60);
const MAX_PASSPHRASE_BYTES: usize = 1024;
const KEY_FILE: &str = ".ssh/spillway_operator";

/// Overwritten when dropped. It has no other copy here, but those that the interface made to
/// bring it are out of reach.
pub struct Passphrase(Vec<u8>);

impl Passphrase {
    /// `None`: empty, too long, or with a character that cannot be given to `ssh`.
    pub fn new(text: String) -> Option<Self> {
        let passphrase = Self(text.into_bytes());
        let bytes = &passphrase.0;
        let good = (1..=MAX_PASSPHRASE_BYTES).contains(&bytes.len())
            && !bytes.iter().any(|b| matches!(b, b'\n' | b'\r' | 0));
        good.then_some(passphrase)
    }
}

impl Drop for Passphrase {
    fn drop(&mut self) {
        self.0.fill(0);
        // The bytes are read again as far as the compiler knows: it keeps the line above.
        std::hint::black_box(&self.0);
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Passphrase(..)")
    }
}

/// How `ssh` gets to use the key.
#[derive(Debug)]
pub enum Unlock {
    Passphrase(Passphrase),
    /// The key is in the `ssh-agent` of the workstation, where every program of the account can
    /// use it.
    Agent,
}

/// The key of the operator, and the account it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub user: String,
    pub file: PathBuf,
}

impl Key {
    /// `user` and `file` where the operator chose other ones.
    pub fn new(user: Option<&str>, file: Option<PathBuf>) -> Result<Self, String> {
        let user = user.unwrap_or(DEFAULT_OPERATOR_USER);
        if !is_account_name(user) {
            return Err("the name of the operator account is not valid".into());
        }
        let file = match file {
            Some(file) => file,
            None => std::env::home_dir()
                .filter(|home| home.is_absolute())
                .ok_or("cannot find the home folder")?
                .join(KEY_FILE),
        };
        Ok(Self {
            user: user.into(),
            file,
        })
    }

    /// The same server under the account of this key. `address` may be a server or an alias of the
    /// `ssh` configuration alone: the account named here wins over the one of that configuration.
    fn address_on(&self, address: &str) -> String {
        let server = address
            .split_once('@')
            .map_or(address, |(_, server)| server);
        format!("{}@{server}", self.user)
    }
}

/// Why nothing was done. After the first two, the next call of a batch would fail the same.
#[derive(Debug)]
pub enum Refused {
    /// The passphrase does not open the key.
    Passphrase,
    /// No way to use the key: the message says what to do.
    Key(String),
    Problem(Problem),
}

/// One command on `named`, under the operator account.
pub fn call(
    named: &Named,
    key: &Key,
    unlock: &Unlock,
    program: Program,
    command: &str,
    args: Map<String, Value>,
) -> Result<Value, Refused> {
    let unreachable = |why: String| Refused::Problem(Problem::Unreachable(why.into()));
    if !key.file.is_file() {
        return Err(Refused::Key(format!(
            "there is no operator key at {}",
            key.file.display()
        )));
    }
    let file = key
        .file
        .to_str()
        // `%` is expanded by ssh, `"` ends the value.
        .filter(|f| !f.contains(['%', '"', '$']))
        .ok_or_else(|| Refused::Key("the operator key has a name ssh cannot take".into()))?;
    let folder = environments::folder().map_err(unreachable)?;
    let pin = Pin {
        name: named.name.clone(),
        file: environments::key_file(&folder, &named.name),
        learn: false,
    };
    let address = key.address_on(&named.address);
    let request = Request {
        command: command.into(),
        actor: Actor::Operator,
        args,
    }
    .to_json();
    let mut options: Vec<String> = vec![
        format!("IdentityFile=\"{file}\""),
        "IdentitiesOnly=yes".into(),
        "AddKeysToAgent=no".into(),
    ];
    let ended = match unlock {
        Unlock::Agent => {
            // Without it, `ssh` would say nothing more than "Permission denied".
            if std::env::var_os("SSH_AUTH_SOCK").is_none() && !cfg!(windows) {
                return Err(Refused::Key(
                    "no ssh-agent runs in this session (SSH_AUTH_SOCK is not set)".into(),
                ));
            }
            options.push("BatchMode=yes".into());
            if !cfg!(windows) {
                // The configuration of `ssh` may keep this key out of the agent.
                options.push("IdentityAgent=SSH_AUTH_SOCK".into());
            }
            let ssh = transport::ssh(&address, &pin, &options, program, Verb::Rpc, LIMIT)
                .map_err(unreachable)?;
            transport::run(ssh, "ssh", Some(&request), LIMIT, |_| {}, |_| {})
                .map_err(unreachable)?
        }
        Unlock::Passphrase(passphrase) => {
            options.push("IdentityAgent=none".into());
            let ssh = transport::ssh(&address, &pin, &options, program, Verb::Rpc, LIMIT)
                .map_err(unreachable)?;
            askpass::run(ssh, passphrase, file, &request)?
        }
    };
    let denied = ended.status == Some(255) && ended.said.contains("Permission denied");
    if denied {
        return Err(Refused::Key(format!(
            "{} does not accept the operator key for the account {}{}",
            named.name,
            key.user,
            match unlock {
                Unlock::Agent => ", or ssh-agent does not hold it",
                Unlock::Passphrase(_) => "",
            }
        )));
    }
    client::reply(&ended, program).map_err(Refused::Problem)
}

/// For the `main` of a program that makes these calls, before anything else: `Some` when `ssh`
/// started it to ask for a passphrase.
pub fn answer_ssh() -> Option<ExitCode> {
    let socket = std::env::var_os(SOCKET)?;
    let prompt = std::env::args().nth(1).unwrap_or_default();
    Some(askpass::ask(&PathBuf::from(socket), &prompt))
}

#[cfg(target_os = "linux")]
mod askpass {
    use std::fs;
    use std::io::{ErrorKind, Read, Write};
    use std::net::Shutdown;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::{Passphrase, Refused, LIMIT, SOCKET};
    use crate::client::Problem;
    use crate::transport::{self, Ended};

    const PATIENCE: Duration = Duration::from_secs(5);
    const MAX_PROMPT_BYTES: u64 = 8 * 1024;

    /// A folder that only this account can enter, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> std::io::Result<Self> {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let base = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute() && p.is_dir())
                .unwrap_or_else(std::env::temp_dir);
            let name = format!(
                "spillway-askpass-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            );
            let folder = base.join(name);
            // Left by a process that had the same number.
            let _ = fs::remove_file(folder.join("ask"));
            let _ = fs::remove_dir(&folder);
            // Fails if it exists: nobody prepared it.
            fs::DirBuilder::new().mode(0o700).create(&folder)?;
            Ok(Self(folder))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("ask"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    /// The parent of a process.
    fn parent(pid: i32) -> Option<u32> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name, in brackets, may hold anything.
        let mut after = stat.rsplit_once(')')?.1.split_whitespace();
        after.nth(1)?.parse().ok()
    }

    /// Whether the other end was started by our `ssh`.
    fn from_ssh(stream: &UnixStream, ssh: u32) -> bool {
        let Ok(peer) = rustix::net::sockopt::socket_peercred(stream) else {
            return false;
        };
        ssh != 0
            && peer.uid == rustix::process::geteuid()
            && parent(peer.pid.as_raw_nonzero().get()) == Some(ssh)
    }

    /// Give the passphrase to `ssh`, once and for this key only.
    pub fn run(
        mut ssh: Command,
        passphrase: &Passphrase,
        key: &str,
        request: &str,
    ) -> Result<Ended, Refused> {
        let failed = |what: &str, e: std::io::Error| {
            Refused::Problem(Problem::Unreachable(format!("{what}: {e}").into()))
        };
        let folder = Folder::new().map_err(|e| failed("cannot prepare the passphrase", e))?;
        let socket = folder.0.join("ask");
        let listener = UnixListener::bind(&socket)
            .and_then(|l| l.set_nonblocking(true).map(|()| l))
            .map_err(|e| failed("cannot prepare the passphrase", e))?;
        let own = std::env::current_exe().map_err(|e| failed("cannot find this program", e))?;
        ssh.env("SSH_ASKPASS", own)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env(SOCKET, &socket)
            .env_remove("SSH_AUTH_SOCK");
        let pid = AtomicU32::new(0);
        let over = AtomicBool::new(false);
        let (ended, wrong) = thread::scope(|threads| {
            let asked = threads.spawn(|| serve(&listener, passphrase, key, &pid, &over));
            let ended = transport::run(
                ssh,
                "ssh",
                Some(request),
                LIMIT,
                |id| pid.store(id, Ordering::SeqCst),
                |_| {},
            );
            over.store(true, Ordering::SeqCst);
            (ended, asked.join().unwrap_or(false))
        });
        if wrong {
            return Err(Refused::Passphrase);
        }
        ended.map_err(|why| Refused::Problem(Problem::Unreachable(why.into())))
    }

    /// Whether `ssh` asked again for the same key: the passphrase does not open it.
    fn serve(
        listener: &UnixListener,
        passphrase: &Passphrase,
        key: &str,
        ssh: &AtomicU32,
        over: &AtomicBool,
    ) -> bool {
        // What `ssh` asks for this key, whatever comes after.
        let expected = format!("Enter passphrase for key '{key}'");
        let mut given = false;
        while !over.load(Ordering::SeqCst) {
            let mut stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }
                Err(_) => return false,
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(PATIENCE));
            let _ = stream.set_write_timeout(Some(PATIENCE));
            if !from_ssh(&stream, ssh.load(Ordering::SeqCst)) {
                continue;
            }
            let mut prompt = String::new();
            let read = (&mut stream)
                .take(MAX_PROMPT_BYTES)
                .read_to_string(&mut prompt);
            // Another key of the configuration, a password, a question: no answer.
            if read.is_err() || !prompt.starts_with(&expected) {
                continue;
            }
            if given {
                return true;
            }
            given = stream.write_all(&passphrase.0).is_ok();
        }
        false
    }

    /// In the program that `ssh` starts: what it prints is the answer.
    pub fn ask(socket: &Path, prompt: &str) -> ExitCode {
        let mut answer = Vec::new();
        let asked = UnixStream::connect(socket).and_then(|mut stream| {
            stream.write_all(prompt.as_bytes())?;
            stream.shutdown(Shutdown::Write)?;
            stream.read_to_end(&mut answer)
        });
        // Held by nothing else until it is gone.
        let answer = Passphrase(answer);
        if asked.is_err() || answer.0.is_empty() {
            return ExitCode::FAILURE;
        }
        let mut out = std::io::stdout();
        let printed = out.write_all(&answer.0).and_then(|()| out.write_all(b"\n"));
        match printed.and_then(|()| out.flush()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod askpass {
    use std::path::Path;
    use std::process::{Command, ExitCode};

    use super::{Passphrase, Refused};
    use crate::transport::Ended;

    pub fn run(_: Command, _: &Passphrase, _: &str, _: &str) -> Result<Ended, Refused> {
        Err(Refused::Key(
            "on this system, the key can only be used through ssh-agent: turn that option on in \
             the configuration"
                .into(),
        ))
    }

    pub fn ask(_: &Path, _: &str) -> ExitCode {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passphrase_is_never_printed_and_has_no_line_break() {
        let given = Passphrase::new("correct horse".into()).unwrap();
        assert_eq!(format!("{given:?}"), "Passphrase(..)");
        assert_eq!(
            format!("{:?}", Unlock::Passphrase(given)),
            "Passphrase(Passphrase(..))"
        );
        for text in ["", "a\nb", "a\rb", "a\0b", &"a".repeat(1025)] {
            assert!(Passphrase::new(text.into()).is_none(), "{text:?}");
        }
    }

    #[test]
    fn the_account_is_checked_and_the_key_can_be_another_one() {
        let key = Key::new(None, Some("/keys/op".into())).unwrap();
        assert_eq!(key.user, "spillway-operator");
        assert_eq!(key.file, PathBuf::from("/keys/op"));
        for user in ["", "-oProxyCommand=x", "a b", "Root"] {
            assert!(Key::new(Some(user), Some("/keys/op".into())).is_err());
        }
    }
    #[test]
    fn the_operator_account_replaces_the_one_of_the_address_if_any() {
        let key = Key::new(Some("op"), Some("/keys/op".into())).unwrap();
        for (address, expected) in [
            ("agent@machine", "op@machine"),
            ("machine", "op@machine"),
            ("machine.example.org", "op@machine.example.org"),
        ] {
            assert_eq!(key.address_on(address), expected);
        }
    }
}
