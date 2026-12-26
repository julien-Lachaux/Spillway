//! `service install|remove|status` with a fake `systemctl`, in a temporary home.
#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_spillway-orchestrator");

/// Written by a shell, so that no handle of this process keeps the script busy.
fn script(file: &Path, text: &str) {
    let mut child = Command::new("sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(file)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn the_service_is_installed_removed_and_a_foreign_unit_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    fs::create_dir(&bin).unwrap();
    script(
        &bin.join("systemctl"),
        "#!/bin/sh\necho \"$@\" >>\"$HOME/asked\"\necho enabled\n",
    );
    let run = |args: &[&str]| -> Output {
        Command::new(BIN)
            .arg("service")
            .args(args)
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .output()
            .unwrap()
    };
    let unit = home
        .path()
        .join(".config/systemd/user/spillway-orchestrator.service");

    assert_eq!(run(&["install"]).status.code(), Some(0));
    let text = fs::read_to_string(&unit).unwrap();
    assert!(
        text.contains(&format!("ExecStart=\"{BIN}\" serve")),
        "{text}"
    );
    assert!(text.contains("Restart=on-failure"), "{text}");
    let asked = fs::read_to_string(home.path().join("asked")).unwrap();
    assert!(
        asked.contains("--user enable spillway-orchestrator.service"),
        "{asked}"
    );

    assert_eq!(run(&["status"]).status.code(), Some(0));
    assert_eq!(run(&["remove"]).status.code(), Some(0));
    assert!(!unit.exists());

    fs::write(&unit, "[Service]\n").unwrap();
    assert_eq!(run(&["install"]).status.code(), Some(1));
    assert_eq!(run(&["remove"]).status.code(), Some(1));
    assert_eq!(fs::read_to_string(&unit).unwrap(), "[Service]\n");
    assert_eq!(run(&["start"]).status.code(), Some(2));
}
