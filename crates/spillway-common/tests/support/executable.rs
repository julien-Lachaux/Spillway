//! Writing a program that a test then has executed, shared by the end-to-end tests of the
//! binaries (`#[path]`).

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Written by another process, never by the test process itself. Tests run on several threads:
/// a child that another thread is starting holds, until its `exec`, every descriptor open in this
/// process, and Linux refuses to run a file that anyone has open for writing ("text file busy").
pub fn write_executable(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut child = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(file)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(text.as_bytes()).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
