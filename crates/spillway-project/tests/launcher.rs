//! End-to-end tests of the launcher: the pinned version runs, from the cache, after its checksum.
#![cfg(unix)]

mod common;

use common::*;
use std::fs;
use std::path::PathBuf;

const PINNED: &str = "99.1.2";
/// Stands for the pinned release: says how it was started.
const FAKE: &str = "#!/bin/sh\necho \"$SPILLWAY_PROJECT_DISPATCHED $*\"\nexit 7\n";

fn target() -> String {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(target_env = "musl") {
        "unknown-linux-musl"
    } else {
        "unknown-linux-gnu"
    };
    format!("{}-{system}", std::env::consts::ARCH)
}

/// A project that pins another version, whose binary should be `FAKE`.
fn pinned() -> (Project, PathBuf) {
    let p = Project::new();
    let text = lock(PINNED, &[(&target(), &sha256(FAKE.as_bytes()))]);
    p.write(".spillway/lock.toml", &text);
    let cached = p
        .dir
        .path()
        .join("cache/spillway/project")
        .join(PINNED)
        .join("spillway-project");
    (p, cached)
}

#[test]
fn the_pinned_version_runs_with_the_same_arguments_and_status() {
    let (p, cached) = pinned();
    p.write_executable(&cached, FAKE);
    // An option only the pinned version knows is its business.
    let o = p.run(&["check", "--json", "--future-option"]);
    assert_eq!(o.status.code(), Some(7), "{}", stderr(&o));
    assert_eq!(
        stdout(&o),
        format!("{PINNED} check --json --future-option\n")
    );
    let o = p.run(&["future-command", "x"]);
    assert_eq!(stdout(&o), format!("{PINNED} future-command x\n"));
}

#[test]
fn rev_uses_the_version_pinned_by_the_commit() {
    let (p, cached) = pinned();
    p.write_executable(&cached, FAKE);
    // The working tree pins the other version, the commit pins this one.
    assert_eq!(p.run(&["check"]).status.code(), Some(7));
    assert_eq!(p.run(&["check", "--rev", "HEAD"]).status.code(), Some(0));
}

#[test]
fn a_missing_version_exits_4_and_nothing_is_fetched() {
    let (p, _) = pinned();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(4));
    let text = stderr(&o);
    assert!(
        text.contains("version_not_installed") && text.contains(PINNED),
        "{text}"
    );
    assert_eq!(fs::read_dir(p.dir.path().join("cache")).unwrap().count(), 0);
    let v = json(&p.run(&["check", "--json"]));
    assert_eq!(
        v["error"]["details"]["problems"][0]["code"],
        "version_not_installed"
    );
}

#[test]
fn a_cached_binary_with_another_checksum_is_never_run() {
    let (p, cached) = pinned();
    p.write_executable(&cached, "#!/bin/sh\ntouch ran\n");
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(4));
    assert!(stderr(&o).contains("binary_checksum_mismatch"));
    assert!(!p.root().join("ran").exists());
    assert!(cached.exists(), "check writes nothing, not even a deletion");
}

#[test]
fn no_loop_when_already_dispatched() {
    let (p, cached) = pinned();
    p.write_executable(&cached, FAKE);
    let o = p
        .command(BIN)
        .arg("check")
        .env("SPILLWAY_PROJECT_DISPATCHED", PINNED)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(4));
    assert!(o.stdout.is_empty());
}

#[test]
fn version_and_help_answer_for_themselves_whatever_the_pin() {
    let (p, cached) = pinned();
    p.write_executable(&cached, FAKE);
    let o = p.run(&["version"]);
    assert_eq!(json(&o)["version"], VERSION);
    assert_eq!(p.run(&["check", "--help"]).status.code(), Some(0));
}

#[test]
fn fetch_answers_from_the_cache_and_starts_nothing() {
    let (p, cached) = pinned();
    p.write_executable(&cached, FAKE);
    let o = p.run(&["fetch"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(stdout(&o), format!("ok: Spillway {PINNED} is ready.\n"));
    let v = json(&p.run(&["fetch", "--json", "--rev", "HEAD"]));
    assert_eq!(v["data"]["version"], VERSION);
}
