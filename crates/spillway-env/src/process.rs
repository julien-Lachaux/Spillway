//! Running an external program: fixed arguments, no shell, a cleared environment, a time limit
//! and a bounded output.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use crate::machine::{Machine, SEARCH_PATH};

const MAX_OUTPUT: u64 = 64 * 1024;
/// What a user-level program needs; nothing else of the caller's environment reaches it.
pub const PASSED_VARIABLES: [&str; 6] = [
    "USER",
    "LOGNAME",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "DBUS_SESSION_BUS_ADDRESS",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Finished {
    /// `None`: ended by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    /// Empty unless asked for.
    pub stderr: String,
}

/// Run to the end, or give the reason why there is no result. On a time-out the program and
/// everything it started are killed.
pub async fn run(
    machine: &Machine,
    program: &Path,
    args: &[&str],
    limit: Duration,
) -> Result<Finished, String> {
    run_with(machine, program, args, limit, &[], false).await
}

/// [`run`] with added variables, and the error output when `errors` is set.
pub async fn run_with(
    machine: &Machine,
    program: &Path,
    args: &[&str],
    limit: Duration,
    variables: &[(&str, &str)],
    errors: bool,
) -> Result<Finished, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .env("PATH", SEARCH_PATH)
        .envs(
            PASSED_VARIABLES
                .iter()
                .filter_map(|name| Some((*name, std::env::var_os(name)?))),
        )
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if errors {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .envs(variables.iter().copied())
        .kill_on_drop(true);
    if let Some(home) = &machine.home {
        command.env("HOME", home);
    }
    // A non-interactive SSH command may lack it, and the user's services are behind it.
    if let (None, Some(uid)) = (std::env::var_os("XDG_RUNTIME_DIR"), machine.uid) {
        command.env("XDG_RUNTIME_DIR", format!("/run/user/{uid}"));
    }
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|e| format!("cannot run: {e}"))?;
    match tokio::time::timeout(limit, finish(&mut child)).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => {
            kill_group(&child);
            let _ = child.kill().await;
            Err(format!("no answer after {} s", limit.as_secs()))
        }
    }
}

async fn finish(child: &mut Child) -> std::io::Result<Finished> {
    // Both at once: a program blocked on a full pipe never ends.
    let (stdout, stderr) = tokio::join!(read(child.stdout.take()), read(child.stderr.take()));
    let (stdout, stderr) = (stdout?, stderr?);
    Ok(Finished {
        code: child.wait().await?.code(),
        stdout,
        stderr,
    })
}

async fn read(pipe: Option<impl AsyncRead + Unpin>) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    if let Some(pipe) = pipe {
        pipe.take(MAX_OUTPUT).read_to_end(&mut bytes).await?;
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(unix)]
pub fn kill_group(child: &Child) {
    use rustix::process::{kill_process_group, Pid, Signal};
    let pid = child.id().and_then(|id| i32::try_from(id).ok());
    if let Some(group) = pid.and_then(Pid::from_raw) {
        let _ = kill_process_group(group, Signal::KILL);
    }
}

#[cfg(not(unix))]
pub fn kill_group(_child: &Child) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    async fn sh(script: &str, limit: Duration) -> Result<Finished, String> {
        let machine = Machine {
            root: "/".into(),
            home: Some("/nonexistent".into()),
            programs: None,
            uid: Some(1000),
            session: None,
        };
        run(&machine, Path::new("/bin/sh"), &["-c", script], limit).await
    }

    const LIMIT: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn status_and_output_are_returned() {
        let done = sh("echo out; echo err >&2; exit 3", LIMIT).await.unwrap();
        assert_eq!((done.code, done.stdout.as_str()), (Some(3), "out\n"));
    }

    #[tokio::test]
    async fn the_environment_is_cleared() {
        assert!(std::env::vars().any(|(k, _)| k.starts_with("CARGO")));
        let done = sh("env; echo HOME is $HOME", LIMIT).await.unwrap();
        assert!(!done.stdout.contains("CARGO"), "{}", done.stdout);
        assert!(done.stdout.contains("HOME is /nonexistent"));
    }

    #[tokio::test]
    async fn output_is_bounded() {
        let done = sh("head -c 1000000 /dev/zero | tr '\\0' x", LIMIT)
            .await
            .unwrap();
        assert_eq!(done.stdout.len() as u64, MAX_OUTPUT);
    }

    #[tokio::test]
    async fn a_slow_program_and_its_children_are_stopped() {
        let started = std::time::Instant::now();
        // The background child keeps the output open: waiting for its end would take 30 s.
        let error = sh("sleep 30 & sleep 30", Duration::from_millis(100))
            .await
            .unwrap_err();
        assert!(error.starts_with("no answer"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn a_missing_program_is_an_error() {
        let machine = Machine {
            root: "/".into(),
            home: None,
            programs: None,
            uid: None,
            session: None,
        };
        let error = run(&machine, Path::new("/nonexistent/x"), &[], LIMIT).await;
        assert!(error.unwrap_err().starts_with("cannot run"));
    }
}
