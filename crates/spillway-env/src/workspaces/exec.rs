//! Running Git and the project's commands: an argv list, no shell, a cleared environment, a
//! time limit, and output that is bounded or streamed line by line.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::machine::{Machine, SEARCH_PATH};
use crate::process::{kill_group, PASSED_VARIABLES};

/// Longest line kept from a program; the rest of the line is dropped.
const MAX_LINE_BYTES: usize = 4096;
/// Time given to read what is left once the program ended: a daemon it started may keep the
/// pipes open for ever.
const DRAIN_LIMIT: Duration = Duration::from_millis(500);

pub struct Spec<'a> {
    pub program: &'a Path,
    pub args: &'a [&'a OsStr],
    pub cwd: &'a Path,
    pub env: &'a [(&'a str, &'a str)],
    pub limit: Duration,
}

fn command(machine: &Machine, spec: &Spec<'_>) -> Command {
    let mut command = Command::new(spec.program);
    command
        .args(spec.args)
        .env_clear()
        .env("PATH", SEARCH_PATH)
        .envs(
            PASSED_VARIABLES
                .iter()
                .filter_map(|name| Some((*name, std::env::var_os(name)?))),
        )
        .current_dir(spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(home) = &machine.home {
        command.env("HOME", home);
    }
    if let (None, Some(uid)) = (std::env::var_os("XDG_RUNTIME_DIR"), machine.uid) {
        command.env("XDG_RUNTIME_DIR", format!("/run/user/{uid}"));
    }
    command.envs(spec.env.iter().copied());
    #[cfg(unix)]
    command.process_group(0);
    command
}

/// Splits a byte stream into lines of at most [`MAX_LINE_BYTES`].
#[derive(Default)]
struct Lines {
    current: Vec<u8>,
}

impl Lines {
    fn push(&mut self, bytes: &[u8], each: &mut dyn FnMut(&str)) {
        for byte in bytes {
            match byte {
                b'\n' => self.flush(each),
                _ if self.current.len() < MAX_LINE_BYTES => self.current.push(*byte),
                _ => {}
            }
        }
    }

    fn flush(&mut self, each: &mut dyn FnMut(&str)) {
        each(&String::from_utf8_lossy(&self.current));
        self.current.clear();
    }

    fn end(&mut self, each: &mut dyn FnMut(&str)) {
        if !self.current.is_empty() {
            self.flush(each);
        }
    }
}

async fn read_some(
    stream: &mut Option<impl AsyncRead + Unpin>,
    buffer: &mut [u8],
) -> std::io::Result<usize> {
    match stream {
        Some(stream) => stream.read(buffer).await,
        None => std::future::pending().await,
    }
}

/// Run to the end, giving every line of both streams to `each`. Returns the exit code (`None`:
/// ended by a signal), or why there is none. On a time-out the program and everything in its
/// process group are killed.
pub async fn stream(
    machine: &Machine,
    spec: &Spec<'_>,
    each: &mut dyn FnMut(&str),
) -> Result<Option<i32>, String> {
    stream_from(machine, spec, Stdio::null(), each).await
}

/// [`stream`], the program reading `input`.
pub async fn stream_from(
    machine: &Machine,
    spec: &Spec<'_>,
    input: Stdio,
    each: &mut dyn FnMut(&str),
) -> Result<Option<i32>, String> {
    let mut child = command(machine, spec)
        .stdin(input)
        .spawn()
        .map_err(|e| format!("cannot run: {e}"))?;
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let (mut out_lines, mut err_lines) = (Lines::default(), Lines::default());
    let (mut out_buf, mut err_buf) = ([0; 4096], [0; 4096]);
    let deadline = tokio::time::sleep(spec.limit);
    let drain = tokio::time::sleep(spec.limit.saturating_add(DRAIN_LIMIT));
    tokio::pin!(deadline, drain);
    let mut status = None;
    while status.is_none() || out.is_some() || err.is_some() {
        tokio::select! {
            read = read_some(&mut out, &mut out_buf) => match read {
                Ok(n) if n > 0 => out_lines.push(&out_buf[..n], each),
                _ => out = None,
            },
            read = read_some(&mut err, &mut err_buf) => match read {
                Ok(n) if n > 0 => err_lines.push(&err_buf[..n], each),
                _ => err = None,
            },
            done = child.wait(), if status.is_none() => {
                status = Some(done.map_err(|e| e.to_string())?);
                drain.as_mut().reset(tokio::time::Instant::now() + DRAIN_LIMIT);
            }
            () = &mut drain, if status.is_some() => break,
            () = &mut deadline, if status.is_none() => {
                kill_group(&child);
                let _ = child.kill().await;
                return Err(format!("still running after {} s: stopped", spec.limit.as_secs()));
            }
        }
    }
    out_lines.end(each);
    err_lines.end(each);
    Ok(status.and_then(|s| s.code()))
}

#[derive(Debug)]
pub struct Captured {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    /// The end of the standard error output, for messages.
    pub stderr: String,
}

/// Run to the end and keep the standard output. An output above `max` bytes is an error: a
/// truncated answer would be read as a complete one.
pub async fn capture(machine: &Machine, spec: &Spec<'_>, max: u64) -> Result<Captured, String> {
    let mut child = command(machine, spec)
        .spawn()
        .map_err(|e| format!("cannot run: {e}"))?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let work = async {
        let read = |stream: Option<tokio::process::ChildStdout>| async move {
            let mut bytes = Vec::new();
            if let Some(stream) = stream {
                stream.take(max + 1).read_to_end(&mut bytes).await?;
            }
            std::io::Result::Ok(bytes)
        };
        let errors = async {
            let (mut kept, mut buffer) = (Vec::new(), [0; 4096]);
            let mut err = err;
            while let Some(stream) = err.as_mut() {
                let n = stream.read(&mut buffer).await?;
                if n == 0 {
                    break;
                }
                kept.extend_from_slice(&buffer[..n]);
                kept.drain(..kept.len().saturating_sub(MAX_LINE_BYTES));
            }
            std::io::Result::Ok(kept)
        };
        let (stdout, stderr) = tokio::join!(read(out), errors);
        let stdout = stdout?;
        if stdout.len() as u64 > max {
            return Err(std::io::Error::other(format!("output above {max} bytes")));
        }
        Ok(Captured {
            code: child.wait().await?.code(),
            stdout,
            stderr: String::from_utf8_lossy(&stderr?).into_owned(),
        })
    };
    match tokio::time::timeout(spec.limit, work).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => {
            kill_group(&child);
            let _ = child.kill().await;
            Err(format!("no answer after {} s", spec.limit.as_secs()))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn machine() -> Machine {
        Machine {
            root: "/".into(),
            home: None,
            programs: None,
            uid: Some(1000),
            session: None,
        }
    }

    async fn sh(script: &str, limit: Duration) -> (Result<Option<i32>, String>, Vec<String>) {
        let args = [OsStr::new("-c"), OsStr::new(script)];
        let spec = Spec {
            program: Path::new("/bin/sh"),
            args: &args,
            cwd: Path::new("/"),
            env: &[("GIVEN", "yes")],
            limit,
        };
        let mut lines = Vec::new();
        let done = stream(&machine(), &spec, &mut |l| lines.push(l.to_string())).await;
        (done, lines)
    }

    const LIMIT: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn both_streams_are_given_line_by_line() {
        let (done, mut lines) = sh("echo $GIVEN; echo two >&2; printf end; exit 3", LIMIT).await;
        lines.sort();
        assert_eq!((done, lines.join(",")), (Ok(Some(3)), "end,two,yes".into()));
    }

    #[tokio::test]
    async fn long_lines_are_cut() {
        let (_, lines) = sh(
            "head -c 100000 /dev/zero | tr '\\0' x; echo; echo after",
            LIMIT,
        )
        .await;
        assert_eq!(
            (lines.len(), lines[0].len(), lines[1].as_str()),
            (2, MAX_LINE_BYTES, "after")
        );
    }

    #[tokio::test]
    async fn a_daemon_holding_the_pipes_does_not_hold_the_caller() {
        let started = std::time::Instant::now();
        let (done, lines) = sh("sleep 20 & echo started", LIMIT).await;
        assert_eq!((done, lines), (Ok(Some(0)), vec!["started".to_string()]));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn the_time_limit_stops_the_whole_group() {
        let started = std::time::Instant::now();
        let (done, _) = sh("sleep 30 & sleep 30", Duration::from_millis(200)).await;
        assert!(done.unwrap_err().contains("stopped"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn an_oversized_capture_is_an_error_not_a_truncation() {
        let args = [OsStr::new("-c"), OsStr::new("echo 0123456789")];
        let spec = Spec {
            program: Path::new("/bin/sh"),
            args: &args,
            cwd: Path::new("/"),
            env: &[],
            limit: LIMIT,
        };
        assert!(capture(&machine(), &spec, 4).await.is_err());
        assert_eq!(
            capture(&machine(), &spec, 64).await.unwrap().stdout,
            b"0123456789\n"
        );
    }
}
