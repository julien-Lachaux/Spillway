//! `spillway routing schedule`: the weekly review as a systemd user timer of the workstation.
//! No root: the units are in the account's own configuration.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use spillway_routing::plain;

use crate::routing::{emit, EXIT_INTERNAL, EXIT_INVALID};

const SERVICE: &str = "spillway-routing-review.service";
const TIMER: &str = "spillway-routing-review.timer";
/// First line of the units: a file without it was not written here and is left alone.
const MARKER: &str = "# Written by 'spillway routing schedule install'.";

const HELP: &str = "\
spillway routing schedule: run 'spillway routing review' every week

Usage: spillway routing schedule install|remove|status

Installs a systemd user timer (no root): Mondays at 09:00, or at the next start of the user
session when the machine was off. 'install' can be run again, for instance after spillway moved.

The timer has no terminal and may have no SSH agent: the keys used to reach the environments
must work with 'ssh -o BatchMode=yes' from a service.

Exit status: 0 done, 1 failure or no systemd, 2 invalid usage.
";

const NO_SYSTEMD: &str = "systemd user services are not available here (no 'systemctl --user'): \
    nothing was scheduled. Run 'spillway routing review' with your system's scheduler instead";

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let args: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words[..] {
        ["-h" | "--help"] => return emit(HELP, 0),
        ["install"] => install(),
        ["remove"] => remove(),
        ["status"] => status(),
        _ => {
            eprintln!(
                "spillway routing: expected 'schedule install', 'remove' or 'status' \
                 (see 'spillway routing schedule --help')"
            );
            return ExitCode::from(EXIT_INVALID);
        }
    };
    match result {
        Ok(text) => emit(&text, 0),
        Err(message) => {
            eprintln!("spillway routing: {}", plain(&message));
            ExitCode::from(EXIT_INTERNAL)
        }
    }
}

fn absolute(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn folder() -> Result<PathBuf, String> {
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .map(|config| config.join("systemd/user"))
        .ok_or_else(|| "cannot find the configuration folder (HOME)".into())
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
    let text = String::from_utf8_lossy(bytes);
    Ok((
        output.status.success(),
        plain(text.lines().next().unwrap_or_default()),
    ))
}

/// Whether there is a user service manager to talk to.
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

/// A value between quotes in a unit; systemd also expands `%`, and `$` in a command line.
fn quoted(path: &Path, command: bool) -> Result<String, String> {
    let text = path
        .to_str()
        .filter(|p| !p.chars().any(char::is_control))
        .ok_or("a path cannot be written in a unit")?;
    let text = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    Ok(if command {
        text.replace('$', "$$")
    } else {
        text
    })
}

fn units() -> Result<[(&'static str, String); 2], String> {
    let program =
        std::env::current_exe().map_err(|e| format!("cannot find the path of spillway: {e}"))?;
    // The user manager may not have the variables of the shell.
    let environment = match absolute("XDG_CONFIG_HOME") {
        Some(path) => format!(
            "Environment=\"XDG_CONFIG_HOME={}\"\n",
            quoted(&path, false)?
        ),
        None => String::new(),
    };
    let service = format!(
        "{MARKER}\n\
         [Unit]\n\
         Description=Spillway: weekly review of the model matrix\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         {environment}\
         ExecStart=\"{}\" routing review\n\
         TimeoutStartSec=15min\n",
        quoted(&program, true)?
    );
    let timer = format!(
        "{MARKER}\n\
         [Unit]\n\
         Description=Spillway: weekly review of the model matrix\n\
         \n\
         [Timer]\n\
         OnCalendar=Mon *-*-* 09:00:00\n\
         Persistent=true\n\
         \n\
         [Install]\n\
         WantedBy=timers.target\n"
    );
    Ok([(SERVICE, service), (TIMER, timer)])
}

/// The content of a unit, `None` when there is none; an error when someone else wrote it.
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
    if !available() {
        return Err(NO_SYSTEMD.into());
    }
    let folder = folder()?;
    let units = units()?;
    // Both are looked at before either is written.
    let before = [ours(&folder.join(SERVICE))?, ours(&folder.join(TIMER))?];
    fs::create_dir_all(&folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    let mut changed = false;
    for ((name, content), before) in units.iter().zip(before) {
        if before.as_ref() != Some(content) {
            let path = folder.join(name);
            fs::write(&path, content)
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            changed = true;
        }
    }
    control(&["daemon-reload"])?;
    control(&["enable", "--now", TIMER])?;
    if changed {
        // A timer already running keeps its old settings.
        control(&["restart", TIMER])?;
    }
    Ok(format!(
        "{TIMER} is installed and enabled: the review runs on Mondays at 09:00.\n\
         Its messages: journalctl --user -u {SERVICE}\n"
    ))
}

fn remove() -> Result<String, String> {
    let folder = folder()?;
    let (service, timer) = (folder.join(SERVICE), folder.join(TIMER));
    let found = [ours(&service)?.is_some(), ours(&timer)?.is_some()];
    if found == [false, false] {
        return Ok("The weekly review is not scheduled: nothing to remove.\n".into());
    }
    let available = available();
    if available && found[1] {
        control(&["disable", "--now", TIMER])?;
    }
    for (path, _) in [service, timer].iter().zip(found).filter(|(_, f)| *f) {
        fs::remove_file(path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
    }
    if available {
        control(&["daemon-reload"])?;
    }
    Ok("The weekly review is no longer scheduled.\n".into())
}

fn status() -> Result<String, String> {
    if !available() {
        return Err(NO_SYSTEMD.into());
    }
    let folder = folder()?;
    if ours(&folder.join(SERVICE))?.is_none() || ours(&folder.join(TIMER))?.is_none() {
        return Ok("Not scheduled: run 'spillway routing schedule install'.\n".into());
    }
    let state = |args: &[&str]| {
        systemctl(args)
            .map(|(_, said)| said)
            .map_err(|e| format!("cannot run systemctl: {e}"))
    };
    Ok(format!(
        "Scheduled: Mondays at 09:00\nTimer: {}, {}\nLast run of the review: {}\n",
        state(&["is-enabled", TIMER])?,
        state(&["is-active", TIMER])?,
        state(&["show", SERVICE, "--property=Result", "--value"])?,
    ))
}
