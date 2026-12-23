//! `spillway-orchestrator service`: `serve` as a systemd user service. No root: the unit is in
//! the account's own configuration.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const UNIT: &str = "spillway-orchestrator.service";
/// First line of the unit: a file without it was not written here and is left alone.
const MARKER: &str = "# Written by 'spillway-orchestrator service install'.";

const HELP: &str = "\
spillway-orchestrator service: run 'serve' as a systemd user service

Usage: spillway-orchestrator service install|remove|status

Installs a user service (no root) that starts with the user session and is restarted after a
failure. On a server, the session has to outlive the logins: 'loginctl enable-linger'.
'install' can be run again, for instance after an update: it restarts the service.

The service has no terminal and may have no SSH agent: the keys used to reach the environments
must work with 'ssh -o BatchMode=yes' from a service.

Exit status: 0 done, 1 failure or no systemd, 2 invalid usage.
";

const NO_SYSTEMD: &str = "systemd user services are not available here (no 'systemctl --user'): \
    nothing was installed. Keep 'spillway-orchestrator serve' running another way";

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let args: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words[..] {
        ["-h" | "--help"] => Ok(HELP.to_string()),
        ["install"] => install(),
        ["remove"] => remove(),
        ["status"] => status(),
        _ => {
            eprintln!("spillway-orchestrator: expected 'service install', 'remove' or 'status'");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("spillway-orchestrator: {message}");
            ExitCode::from(1)
        }
    }
}

fn absolute(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn unit_path() -> Result<PathBuf, String> {
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .map(|config| config.join("systemd/user").join(UNIT))
        .ok_or_else(|| "cannot find the configuration folder: set HOME".into())
}

/// `systemctl --user <args>`: whether it succeeded, and its first line of output.
fn systemctl(args: &[&str]) -> io::Result<(bool, String)> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    let bytes = if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    };
    let said = String::from_utf8_lossy(bytes)
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    Ok((output.status.success(), said))
}

fn available() -> bool {
    cfg!(unix) && matches!(systemctl(&["show-environment"]), Ok((true, _)))
}

fn control(args: &[&str]) -> Result<(), String> {
    let what = args.join(" ");
    match systemctl(args) {
        Ok((true, _)) => Ok(()),
        Ok((false, said)) => Err(format!("'systemctl --user {what}' failed: {said}")),
        Err(e) => Err(format!("cannot run systemctl: {e}")),
    }
}

/// A value between quotes in a unit; systemd also expands `%`.
fn quoted(path: &Path) -> Result<String, String> {
    let text = path
        .to_str()
        .filter(|p| !p.chars().any(char::is_control))
        .ok_or("a path cannot be written in a unit")?;
    Ok(text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%"))
}

fn unit() -> Result<String, String> {
    let program = std::env::current_exe()
        .map_err(|e| format!("cannot find the path of spillway-orchestrator: {e}"))?;
    // The user manager may not have the variables of the shell. `serve` runs `spillway-env`,
    // installed beside it, and `ssh`.
    let beside = program.parent().unwrap_or(Path::new("/"));
    let mut environment = format!(
        "Environment=\"PATH={}:/usr/local/bin:/usr/bin:/bin\"\n",
        quoted(beside)?
    );
    for name in ["XDG_CONFIG_HOME", "XDG_STATE_HOME"] {
        if let Some(path) = absolute(name) {
            environment.push_str(&format!("Environment=\"{name}={}\"\n", quoted(&path)?));
        }
    }
    // `$` is expanded in a command line.
    Ok(format!(
        "{MARKER}\n\
         [Unit]\n\
         Description=Spillway orchestrator\n\
         \n\
         [Service]\n\
         {environment}\
         ExecStart=\"{}\" serve\n\
         Restart=on-failure\n\
         RestartSec=30\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        quoted(&program)?.replace('$', "$$")
    ))
}

/// The unit as it is, `None` when there is none; an error when someone else wrote it.
fn ours(path: &Path) -> Result<Option<String>, String> {
    let shown = path.display();
    let other = || format!("{shown} was not written by spillway: it is left alone");
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {shown}: {e}")),
        Ok(meta) if !meta.is_file() => return Err(other()),
        Ok(_) => {}
    }
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    if text.lines().next() != Some(MARKER) {
        return Err(other());
    }
    Ok(Some(text))
}

fn install() -> Result<String, String> {
    if rustix::process::geteuid().is_root() {
        return Err("it never runs as root".into());
    }
    if !available() {
        return Err(NO_SYSTEMD.into());
    }
    let path = unit_path()?;
    let unit = unit()?;
    ours(&path)?;
    let folder = path.parent().unwrap_or(&path);
    fs::create_dir_all(folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    fs::write(&path, unit).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    control(&["daemon-reload"])?;
    control(&["enable", UNIT])?;
    // Also starts it; a running one takes the new program.
    control(&["restart", UNIT])?;
    Ok(format!(
        "{UNIT} is installed, enabled and started.\n\
         Its messages: journalctl --user -u {UNIT}\n\
         To keep it running without a login: loginctl enable-linger\n"
    ))
}

fn remove() -> Result<String, String> {
    let path = unit_path()?;
    if ours(&path)?.is_none() {
        return Ok("The service is not installed: nothing to remove.\n".into());
    }
    let available = available();
    if available {
        control(&["disable", "--now", UNIT])?;
    }
    fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
    if available {
        control(&["daemon-reload"])?;
    }
    Ok("The service is removed.\n".into())
}

fn status() -> Result<String, String> {
    if !available() {
        return Err(NO_SYSTEMD.into());
    }
    if ours(&unit_path()?)?.is_none() {
        return Ok("Not installed: run 'spillway-orchestrator service install'.\n".into());
    }
    let state = |args: &[&str]| {
        systemctl(args)
            .map(|(_, said)| said)
            .map_err(|e| format!("cannot run systemctl: {e}"))
    };
    Ok(format!(
        "Installed: {}, {}\n",
        state(&["is-enabled", UNIT])?,
        state(&["is-active", UNIT])?
    ))
}
