//! How `ssh` and `ssh-keygen` get a passphrase from the application, and nobody else: they start
//! this same program as their `SSH_ASKPASS`, which asks on a channel that only this account can
//! open. The application answers only what the program it started asks.
//!
//! On the channel, one line each way: what is asked, then the answer. A refusal is an end
//! without an answer.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(any(target_os = "linux", windows)), path = "none.rs")]
mod channel;

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use channel::Listener;

use crate::client::Problem;
use crate::operator::{Passphrase, Refused, LIMIT, MAX_PASSPHRASE_BYTES, SOCKET};
use crate::transport::{self, Ended};

/// For the other end to say or read its line.
const PATIENCE: Duration = Duration::from_secs(5);
const MAX_PROMPT_BYTES: usize = 8 * 1024;
/// `ssh` cuts the name of the key in its question.
const MAX_ASKED_NAME_BYTES: usize = 100;
/// `git`, a shell, `ssh`: more than there ever is between them.
const MAX_DEPTH: usize = 6;

/// Where the question may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// The program we start asks itself: `ssh`, `ssh-keygen`.
    Started,
    /// So may a program below it: `git` starts `ssh`.
    Below,
}

/// The program of OpenSSH to start: on Windows the one of the system, as the one of Git may come
/// first in the path and cannot ask here.
pub fn openssh(program: &str) -> PathBuf {
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        let file = Path::new(&root)
            .join(r"System32\OpenSSH")
            .join(program)
            .with_extension("exe");
        if file.is_file() {
            return file;
        }
    }
    program.into()
}

/// Whether this `ssh`, and what comes with it, can ask here. The error says what to do.
pub fn usable(ssh: &Path) -> Result<(), String> {
    channel::usable(ssh)
}

/// Where one program is about to ask.
pub struct Channel {
    listener: Listener,
    own: PathBuf,
}

impl Channel {
    pub fn open() -> io::Result<Self> {
        Ok(Self {
            listener: Listener::new()?,
            own: std::env::current_exe()?,
        })
    }

    /// Run `command` through `work`, and meanwhile give what `reply` says to each question.
    /// `work` gives the number of the process as soon as it is started.
    pub fn answering<'a, T>(
        self,
        mut command: Command,
        asker: Asker,
        mut reply: impl FnMut(&[u8]) -> Option<&'a Passphrase> + Send,
        work: impl FnOnce(Command, &dyn Fn(u32)) -> T,
    ) -> T {
        command
            .env("SSH_ASKPASS", &self.own)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env(SOCKET, self.listener.address());
        let pid = AtomicU32::new(0);
        let over = AtomicBool::new(false);
        thread::scope(|threads| {
            threads.spawn(|| serve(&self.listener, asker, &mut reply, &pid, &over));
            let done = work(command, &|id| pid.store(id, Ordering::SeqCst));
            over.store(true, Ordering::SeqCst);
            done
        })
    }
}

/// Give the passphrase to `ssh`, once and for this key only.
pub fn run(
    mut ssh: Command,
    passphrase: &Passphrase,
    key: &str,
    request: &str,
) -> Result<Ended, Refused> {
    usable(Path::new(ssh.get_program())).map_err(Refused::Key)?;
    let unreachable = |why: String| Refused::Problem(Problem::Unreachable(why.into()));
    let channel =
        Channel::open().map_err(|e| unreachable(format!("cannot prepare the passphrase: {e}")))?;
    ssh.env_remove("SSH_AUTH_SOCK");
    let expected = question(key);
    let (mut given, mut wrong) = (false, false);
    let ended = channel.answering(
        ssh,
        Asker::Started,
        |asked| {
            // Another key of the configuration, a password, a question: no answer.
            if !asked.starts_with(&expected) {
                return None;
            }
            // Asked again: the passphrase does not open the key.
            wrong = given;
            given = true;
            (!wrong).then_some(passphrase)
        },
        |ssh, started| transport::run(ssh, "ssh", Some(request), LIMIT, started, |_| {}),
    );
    if wrong {
        return Err(Refused::Passphrase);
    }
    ended.map_err(unreachable)
}

/// How the question of `ssh` for this key starts.
fn question(key: &str) -> Vec<u8> {
    let mut start = ASKS_FOR_KEY.as_bytes().to_vec();
    let name = key.as_bytes();
    start.extend(name.iter().take(MAX_ASKED_NAME_BYTES));
    // A longer name is written whole by some versions.
    if name.len() <= MAX_ASKED_NAME_BYTES {
        start.push(b'\'');
    }
    start
}

const ASKS_FOR_KEY: &str = "Enter passphrase for key '";

/// The key that a question of `ssh` names, cut if it is long. `None`: another question.
pub fn asked_key(asked: &[u8]) -> Option<&str> {
    let name = std::str::from_utf8(asked)
        .ok()?
        .strip_prefix(ASKS_FOR_KEY)?;
    let name = name.trim_end().trim_end_matches(':').trim_end_matches('\'');
    (!name.is_empty()).then_some(name)
}

/// Whether `file` is the key that a question names.
pub fn is_asked(file: &Path, asked: &str) -> bool {
    let plain = |name: &str| {
        if cfg!(windows) {
            // Of its own making: `C:\Users\me/.ssh/id_ed25519`.
            name.replace('\\', "/").to_ascii_lowercase()
        } else {
            name.to_string()
        }
    };
    let (file, asked) = (plain(&file.to_string_lossy()), plain(asked));
    file == asked || (asked.len() >= MAX_ASKED_NAME_BYTES && file.starts_with(&asked))
}

/// Whether what we started, `pid`, is what asks.
fn is_ours(parent: Option<u32>, pid: u32, asker: Asker) -> bool {
    let depth = match asker {
        Asker::Started => 1,
        Asker::Below => MAX_DEPTH,
    };
    pid != 0
        && std::iter::successors(parent, |&p| channel::parent_of(p))
            .take(depth)
            .any(|p| p == pid)
}

fn serve<'a>(
    listener: &Listener,
    asker: Asker,
    reply: &mut impl FnMut(&[u8]) -> Option<&'a Passphrase>,
    pid: &AtomicU32,
    over: &AtomicBool,
) {
    while !over.load(Ordering::SeqCst) {
        let mut asking = match listener.accept(PATIENCE) {
            Ok(Some(asking)) => asking,
            Ok(None) => {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(_) => return,
        };
        if !is_ours(asking.parent(), pid.load(Ordering::SeqCst), asker) {
            continue;
        }
        let mut asked = Vec::with_capacity(MAX_PROMPT_BYTES);
        if read_line(&mut asking, &mut asked).is_err() {
            continue;
        }
        if let Some(passphrase) = reply(&asked) {
            let _ = asking
                .write_all(&passphrase.0)
                .and_then(|()| asking.write_all(b"\n"));
            asking.wait_until_read();
        }
    }
}

/// One line, without its end, that fits in the capacity of `line`: no other copy is made.
fn read_line(from: &mut impl Read, line: &mut Vec<u8>) -> io::Result<()> {
    let mut byte = [0];
    loop {
        if from.read(&mut byte)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if byte[0] == b'\n' {
            return Ok(());
        }
        if line.len() == line.capacity() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        line.push(byte[0]);
    }
}

/// What the application answers to `prompt`.
fn answer(address: &std::ffi::OsStr, prompt: &str) -> io::Result<Passphrase> {
    let mut stream = channel::connect(address, PATIENCE)?;
    // Only the first line of a question matters, and the application reads no more.
    let first = prompt.lines().next().unwrap_or_default();
    stream.write_all(format!("{first}\n").as_bytes())?;
    let mut answer = Passphrase(Vec::with_capacity(MAX_PASSPHRASE_BYTES));
    read_line(&mut stream, &mut answer.0)?;
    Ok(answer)
}

/// In the program that `ssh` starts: what it prints is the answer.
pub fn ask(address: &std::ffi::OsStr, prompt: &str) -> ExitCode {
    let Ok(answer) = answer(address, prompt) else {
        return ExitCode::FAILURE;
    };
    let mut out = io::stdout();
    let printed = out.write_all(&answer.0).and_then(|()| out.write_all(b"\n"));
    match printed.and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;

    /// What each of `prompts` is answered, asked by this process as if `pid` was the program that
    /// was started, and the questions that came through.
    fn asked(pid: u32, asker: Asker, prompts: &[&str]) -> (Vec<Option<String>>, Vec<String>) {
        let listener = Listener::new().unwrap();
        let passphrase = Passphrase::new("correct horse".into()).unwrap();
        let (pid, over) = (AtomicU32::new(pid), AtomicBool::new(false));
        let mut heard = Vec::new();
        let mut reply = |asked: &[u8]| {
            heard.push(String::from_utf8(asked.to_vec()).unwrap());
            asked.starts_with(b"Enter").then_some(&passphrase)
        };
        let answers = thread::scope(|threads| {
            threads.spawn(|| serve(&listener, asker, &mut reply, &pid, &over));
            let answers = prompts
                .iter()
                .map(|prompt| {
                    let answer = answer(listener.address(), prompt).ok()?;
                    Some(String::from_utf8(answer.0.clone()).unwrap())
                })
                .collect();
            over.store(true, Ordering::SeqCst);
            answers
        });
        (answers, heard)
    }

    fn parent(pid: u32) -> u32 {
        channel::parent_of(pid).unwrap()
    }

    #[test]
    fn a_question_is_read_and_answered_or_not() {
        let started = parent(std::process::id());
        let prompts = ["Enter this:", "Are you sure?\nReally?", "", "Enter that:"];
        let (answers, heard) = asked(started, Asker::Started, &prompts);
        let given = Some("correct horse".to_string());
        assert_eq!(answers, [given.clone(), None, None, given]);
        assert_eq!(heard, ["Enter this:", "Are you sure?", "", "Enter that:"]);
    }

    #[test]
    fn a_process_that_we_did_not_start_gets_nothing() {
        for pid in [0, std::process::id()] {
            for asker in [Asker::Started, Asker::Below] {
                let (answers, heard) = asked(pid, asker, &["Enter this:"]);
                assert_eq!(answers, [None]);
                assert!(heard.is_empty());
            }
        }
    }

    #[test]
    fn only_git_may_have_another_program_between() {
        let own = std::process::id();
        let above = parent(parent(own));
        let at = |pid, asker| is_ours(Some(parent(own)), pid, asker);
        assert!(at(parent(own), Asker::Started));
        assert!(at(above, Asker::Below));
        assert!(!at(above, Asker::Started));
        assert!(!is_ours(None, above, Asker::Below));
    }

    #[test]
    fn a_question_names_its_key() {
        let expected = question("/keys/op");
        for (asked, ours) in [
            ("Enter passphrase for key '/keys/op': ", true),
            ("Enter passphrase for key '/keys/other': ", false),
            ("Enter passphrase for key '/keys/op2': ", false),
            ("agent@machine's password: ", false),
        ] {
            assert_eq!(asked.as_bytes().starts_with(&expected), ours, "{asked}");
        }
        assert_eq!(
            asked_key(b"Enter passphrase for key '/keys/it's': "),
            Some("/keys/it's")
        );
        assert_eq!(asked_key(b"agent@machine's password: "), None);
        assert_eq!(asked_key(b"Enter passphrase for key ''"), None);
        assert!(is_asked(Path::new("/keys/op"), "/keys/op"));
        assert!(!is_asked(Path::new("/keys/op2"), "/keys/op"));
    }

    #[test]
    fn a_long_name_is_recognised_cut_or_whole() {
        let key = format!("/{}", "k".repeat(120));
        let expected = question(&key);
        for name in [&key[..100], &key] {
            let prompt = format!("Enter passphrase for key '{name}': ");
            assert!(prompt.as_bytes().starts_with(&expected));
            let asked = asked_key(prompt.as_bytes()).unwrap();
            assert!(is_asked(Path::new(&key), asked));
        }
    }
}
