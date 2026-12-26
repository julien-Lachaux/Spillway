//! Running the CLI: a cleared environment, no shell, a time limit, capped output.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use crate::EngineError;

/// Most bytes read from one JSON answer. More is refused, not truncated.
const MAX_STDOUT: usize = 16 << 20;
/// Bytes kept of the error output: the end, where the message is.
const MAX_STDERR: usize = 16 << 10;
/// Bytes kept of one log line before it is cleaned and capped in characters.
const MAX_LINE: usize = 20 << 10;

/// The variables the CLI needs to find its storage and the user's systemd session. Nothing else
/// of the calling process reaches it.
const PASSED_VARIABLES: [&str; 7] = [
    "HOME",
    "USER",
    "LOGNAME",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "DBUS_SESSION_BUS_ADDRESS",
];
/// Fixed search path for the CLI's own helpers.
const SEARCH_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

pub(super) struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

pub(super) struct Lines {
    pub success: bool,
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
}

/// How the adapter reaches the CLI; replaced in tests.
#[async_trait]
pub(super) trait Exec: Send + Sync {
    /// `limit`: `None` waits as long as it takes.
    async fn run(&self, args: &[String], limit: Option<Duration>) -> Result<Output, EngineError>;

    /// `systemd-run` with these arguments, in the same environment.
    async fn run_scope(&self, args: &[String], limit: Duration) -> Result<Output, EngineError>;

    /// Keep the last `tail` lines of each stream, whatever the amount of output.
    async fn run_lines(
        &self,
        args: &[String],
        limit: Duration,
        tail: usize,
    ) -> Result<Lines, EngineError>;
}

pub(super) struct ProcessExec {
    program: PathBuf,
    scope_program: PathBuf,
    environment: Vec<(&'static str, OsString)>,
}

impl ProcessExec {
    pub fn new(program: PathBuf, scope_program: PathBuf) -> Self {
        let mut environment: Vec<_> = PASSED_VARIABLES
            .into_iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?)))
            .collect();
        environment.push(("PATH", SEARCH_PATH.into()));
        Self {
            program,
            scope_program,
            environment,
        }
    }

    async fn output(
        &self,
        program: &Path,
        args: &[String],
        limit: Option<Duration>,
    ) -> Result<Output, EngineError> {
        within(args, limit, async {
            let mut child = self.spawn(program, args)?;
            let (out, err) = (child.stdout.take(), child.stderr.take());
            let (stdout, stderr) = tokio::try_join!(read_capped(out), read_end(err))?;
            let status = child.wait().await.map_err(io_error)?;
            Ok(Output {
                success: status.success(),
                stdout,
                stderr: String::from_utf8_lossy(&stderr).into_owned(),
            })
        })
        .await
    }

    fn spawn(&self, program: &Path, args: &[String]) -> Result<Child, EngineError> {
        Command::new(program)
            .args(args)
            .env_clear()
            .envs(self.environment.iter().map(|(k, v)| (k, v)))
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Dropped on a time-out or an early error: the process does not outlive the call.
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| EngineError::Unavailable(format!("cannot run the engine CLI: {e}")))
    }
}

fn io_error(error: std::io::Error) -> EngineError {
    EngineError::Unavailable(format!("engine CLI: {error}"))
}

/// Names the command without its arguments, which may hold environment values.
fn timed_out(args: &[String], limit: Duration) -> EngineError {
    let command = args.first().map_or("", String::as_str);
    EngineError::Timeout(format!("{command}: no answer after {limit:?}"))
}

async fn within<T>(
    args: &[String],
    limit: Option<Duration>,
    work: impl std::future::Future<Output = Result<T, EngineError>>,
) -> Result<T, EngineError> {
    match limit {
        None => work.await,
        Some(limit) => tokio::time::timeout(limit, work)
            .await
            .unwrap_or_else(|_| Err(timed_out(args, limit))),
    }
}

#[async_trait]
impl Exec for ProcessExec {
    async fn run(&self, args: &[String], limit: Option<Duration>) -> Result<Output, EngineError> {
        self.output(&self.program, args, limit).await
    }

    async fn run_scope(&self, args: &[String], limit: Duration) -> Result<Output, EngineError> {
        self.output(&self.scope_program, args, Some(limit)).await
    }

    async fn run_lines(
        &self,
        args: &[String],
        limit: Duration,
        tail: usize,
    ) -> Result<Lines, EngineError> {
        within(args, Some(limit), async {
            let mut child = self.spawn(&self.program, args)?;
            let (out, err) = (child.stdout.take(), child.stderr.take());
            let (stdout, stderr) = tokio::try_join!(read_lines(out, tail), read_lines(err, tail))?;
            let status = child.wait().await.map_err(io_error)?;
            Ok(Lines {
                success: status.success(),
                stdout,
                stderr,
            })
        })
        .await
    }
}

/// Everything, or an error past [`MAX_STDOUT`].
async fn read_capped(stream: Option<impl AsyncRead + Unpin>) -> Result<Vec<u8>, EngineError> {
    let mut bytes = Vec::new();
    if let Some(stream) = stream {
        let limit = MAX_STDOUT as u64 + 1;
        stream
            .take(limit)
            .read_to_end(&mut bytes)
            .await
            .map_err(io_error)?;
    }
    if bytes.len() > MAX_STDOUT {
        return Err(EngineError::UntrustedOutput(format!(
            "answer larger than {MAX_STDOUT} bytes"
        )));
    }
    Ok(bytes)
}

/// The last [`MAX_STDERR`] bytes.
async fn read_end(stream: Option<impl AsyncRead + Unpin>) -> Result<Vec<u8>, EngineError> {
    let mut kept = Vec::new();
    let Some(mut stream) = stream else {
        return Ok(kept);
    };
    let mut chunk = vec![0; 8192];
    loop {
        let n = stream.read(&mut chunk).await.map_err(io_error)?;
        if n == 0 {
            return Ok(kept);
        }
        kept.extend_from_slice(&chunk[..n]);
        let excess = kept.len().saturating_sub(MAX_STDERR);
        kept.drain(..excess);
    }
}

/// The last `tail` lines, each cut at [`MAX_LINE`] bytes.
async fn read_lines(
    stream: Option<impl AsyncRead + Unpin>,
    tail: usize,
) -> Result<Vec<String>, EngineError> {
    let mut lines = VecDeque::new();
    let Some(mut stream) = stream else {
        return Ok(Vec::new());
    };
    let mut keep = |line: &mut Vec<u8>| {
        if lines.len() == tail {
            lines.pop_front();
        }
        if tail > 0 {
            lines.push_back(String::from_utf8_lossy(line).into_owned());
        }
        line.clear();
    };
    let mut chunk = vec![0; 8192];
    let mut line = Vec::new();
    let mut open = false;
    loop {
        let n = stream.read(&mut chunk).await.map_err(io_error)?;
        if n == 0 {
            if open {
                keep(&mut line);
            }
            return Ok(lines.into());
        }
        for part in chunk[..n].split_inclusive(|b| *b == b'\n') {
            let (text, ends) = match part.strip_suffix(b"\n") {
                Some(text) => (text, true),
                None => (part, false),
            };
            let room = MAX_LINE - line.len();
            line.extend_from_slice(&text[..text.len().min(room)]);
            open = !ends;
            if ends {
                keep(&mut line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shell stands for the CLI: the tests need a process, not Podman.
    fn shell() -> ProcessExec {
        ProcessExec::new("/bin/sh".into(), "/bin/echo".into())
    }

    fn script(text: &str) -> Vec<String> {
        vec!["-c".into(), text.into()]
    }

    const LIMIT: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn output_and_status_are_returned() {
        let out = shell()
            .run(&script("echo out; echo err >&2; exit 3"), Some(LIMIT))
            .await
            .unwrap();
        assert!(!out.success);
        assert_eq!(out.stdout, b"out\n");
        assert_eq!(out.stderr, "err\n");
    }

    #[tokio::test]
    async fn the_environment_is_cleared() {
        // Cargo sets CARGO_* variables for the test process itself.
        assert!(std::env::vars().any(|(k, _)| k.starts_with("CARGO")));
        let out = shell().run(&script("env"), Some(LIMIT)).await.unwrap();
        for line in String::from_utf8(out.stdout).unwrap().lines() {
            let name = line.split('=').next().unwrap();
            assert!(
                PASSED_VARIABLES.contains(&name) || ["PATH", "PWD", "SHLVL", "_"].contains(&name),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn a_slow_call_is_killed_and_its_arguments_are_not_reported() {
        let started = std::time::Instant::now();
        let error = shell()
            .run(
                &script("exec sleep 30 # secret"),
                Some(Duration::from_millis(100)),
            )
            .await
            .err()
            .unwrap();
        assert_eq!(error.variant(), "timeout");
        assert!(!error.to_string().contains("secret"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn an_oversized_answer_is_refused() {
        let error = shell()
            .run(&script("head -c 17000000 /dev/zero"), Some(LIMIT))
            .await
            .err()
            .unwrap();
        assert_eq!(error.variant(), "untrusted_output");
    }

    #[tokio::test]
    async fn only_the_end_of_a_long_error_is_kept() {
        let out = shell()
            .run(
                &script("head -c 100000 /dev/zero >&2; echo end >&2"),
                Some(LIMIT),
            )
            .await
            .unwrap();
        assert_eq!(out.stderr.len(), MAX_STDERR);
        assert!(out.stderr.ends_with("end\n"));
    }

    #[tokio::test]
    async fn lines_are_bounded_in_number_and_length() {
        let text = "i=0; while [ $i -lt 50 ]; do echo l$i; i=$((i+1)); done; \
                    head -c 100000 /dev/zero | tr '\\0' x; printf '\\nend'";
        let out = shell().run_lines(&script(text), LIMIT, 3).await.unwrap();
        assert!(out.success && out.stderr.is_empty());
        assert_eq!(out.stdout.len(), 3);
        assert_eq!(out.stdout[0], "l49");
        assert_eq!(out.stdout[1].len(), MAX_LINE);
        assert_eq!(out.stdout[2], "end");
    }

    #[tokio::test]
    async fn a_missing_program_is_an_unavailable_engine() {
        let error = ProcessExec::new("/nonexistent/engine".into(), "/nonexistent/run".into())
            .run(&[], Some(LIMIT))
            .await
            .err()
            .unwrap();
        assert_eq!(error.variant(), "unavailable");
    }
}
