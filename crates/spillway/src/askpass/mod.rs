//! How `ssh` gets a passphrase from the application, and nobody else: `ssh` starts this same
//! program as its `SSH_ASKPASS`, which asks on a channel that only this account can open. The
//! application answers the direct child of the `ssh` it started, once, and for one key.
//!
//! On the channel, one line each way: what `ssh` asks, then the answer. A refusal is an end
//! without an answer.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod channel;

use std::io::{self, Read, Write};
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

/// Give the passphrase to `ssh`, once and for this key only.
pub fn run(
    mut ssh: Command,
    passphrase: &Passphrase,
    key: &str,
    request: &str,
) -> Result<Ended, Refused> {
    channel::usable().map_err(Refused::Key)?;
    let failed = |what: &str, e: io::Error| {
        Refused::Problem(Problem::Unreachable(format!("{what}: {e}").into()))
    };
    let listener = Listener::new().map_err(|e| failed("cannot prepare the passphrase", e))?;
    let own = std::env::current_exe().map_err(|e| failed("cannot find this program", e))?;
    ssh.env("SSH_ASKPASS", own)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(SOCKET, listener.address())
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

/// How the question of `ssh` for this key starts.
fn question(key: &str) -> Vec<u8> {
    let mut start = b"Enter passphrase for key '".to_vec();
    let name = key.as_bytes();
    start.extend(name.iter().take(MAX_ASKED_NAME_BYTES));
    // A longer name is written whole by some versions.
    if name.len() <= MAX_ASKED_NAME_BYTES {
        start.push(b'\'');
    }
    start
}

/// Whether `ssh` asked again for the same key: the passphrase does not open it.
fn serve(
    listener: &Listener,
    passphrase: &Passphrase,
    key: &str,
    ssh: &AtomicU32,
    over: &AtomicBool,
) -> bool {
    let expected = question(key);
    let mut given = false;
    while !over.load(Ordering::SeqCst) {
        let mut asking = match listener.accept(PATIENCE) {
            Ok(Some(asking)) => asking,
            Ok(None) => {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(_) => return false,
        };
        let ssh = ssh.load(Ordering::SeqCst);
        if ssh == 0 || asking.parent() != Some(ssh) {
            continue;
        }
        // Another key of the configuration, a password, a question: no answer.
        let mut asked = Vec::with_capacity(MAX_PROMPT_BYTES);
        if read_line(&mut asking, &mut asked).is_err() || !asked.starts_with(&expected) {
            continue;
        }
        if given {
            return true;
        }
        given = asking
            .write_all(&passphrase.0)
            .and_then(|()| asking.write_all(b"\n"))
            .is_ok();
        asking.wait_until_read();
    }
    false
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

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "/keys/op";

    /// What each of `prompts` is answered, asked by this process as if `ssh` was its parent, and
    /// what `serve` says at the end.
    fn asked(ssh: u32, prompts: &[&str]) -> (Vec<Option<String>>, bool) {
        let listener = Listener::new().unwrap();
        let passphrase = Passphrase::new("correct horse".into()).unwrap();
        let (ssh, over) = (AtomicU32::new(ssh), AtomicBool::new(false));
        thread::scope(|threads| {
            let served = threads.spawn(|| serve(&listener, &passphrase, KEY, &ssh, &over));
            let answers = prompts
                .iter()
                .map(|prompt| {
                    let answer = answer(listener.address(), prompt).ok()?;
                    Some(String::from_utf8(answer.0.clone()).unwrap())
                })
                .collect();
            over.store(true, Ordering::SeqCst);
            (answers, served.join().unwrap())
        })
    }

    fn started_this_process() -> u32 {
        channel::parent_of(std::process::id()).unwrap()
    }

    #[test]
    fn only_the_question_for_the_key_is_answered_and_once() {
        let right = "Enter passphrase for key '/keys/op': ";
        let (answers, wrong) = asked(
            started_this_process(),
            &[
                "Enter passphrase for key '/keys/other': ",
                "Enter passphrase for key '/keys/op2': ",
                "agent@machine's password: ",
                "The authenticity of host 'x' can't be established.\nAre you sure?",
                "",
                right,
            ],
        );
        assert_eq!(answers[..5], vec![None; 5]);
        assert_eq!(answers[5].as_deref(), Some("correct horse"));
        assert!(!wrong);
        let (answers, wrong) = asked(started_this_process(), &[right, right]);
        assert_eq!(answers, [Some("correct horse".into()), None]);
        assert!(wrong);
    }

    #[test]
    fn a_process_that_ssh_did_not_start_gets_nothing() {
        for ssh in [0, std::process::id()] {
            let (answers, wrong) = asked(ssh, &["Enter passphrase for key '/keys/op': "]);
            assert_eq!(answers, [None]);
            assert!(!wrong);
        }
    }

    #[test]
    fn a_long_name_is_recognised_cut_or_whole() {
        let key = format!("/{}", "k".repeat(120));
        let expected = question(&key);
        for asked in [&key[..100], &key] {
            let prompt = format!("Enter passphrase for key '{asked}': ");
            assert!(prompt.as_bytes().starts_with(&expected));
        }
    }
}
