//! End-to-end tests of the managed pre-push hook, with a fake run queue client.
#![cfg(unix)]

mod common;

use common::*;
use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Takes its answers from the file `answers`, one word per call: a status, or `run` (also once
/// the file is used up) to run the command here, as a runner would. Logs its arguments.
const FAKE_RUNQ: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >>"$here/calls"
answer=$(sed -n 1p "$here/answers" 2>/dev/null)
[ -z "$answer" ] || sed -i 1d "$here/answers"
case "$answer" in
  '' | run) while [ "$1" != -- ]; do shift; done; shift; exec "$@" ;;
  *) exit "$answer" ;;
esac
"#;

/// A project whose clone uses the managed hook, with an empty remote named `origin`.
fn project() -> Project {
    let p = Project::new();
    std::os::unix::fs::symlink(BIN, p.bin().join("spillway-project")).unwrap();
    p.write_executable(&p.bin().join("runq-remote"), FAKE_RUNQ);
    let remote = p.dir.path().join("remote.git");
    p.git(&["init", "-q", "--bare", remote.to_str().unwrap()]);
    p.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    p.git(&["config", "core.hooksPath", ".spillway/hooks"]);
    p.git(&["config", "runq.host", "runner-1"]);
    p
}

fn answers(p: &Project, words: &[&str]) {
    fs::write(p.bin().join("answers"), words.join("\n") + "\n").unwrap();
}

fn calls(p: &Project) -> Vec<String> {
    fs::read_to_string(p.bin().join("calls"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn push_with(p: &Project, args: &[&str], interval: &str, limit: &str) -> Output {
    p.command("git")
        .arg("push")
        .args(args)
        .env("SPILLWAY_TEST_HOOK_INTERVAL", interval)
        .env("SPILLWAY_TEST_HOOK_LIMIT", limit)
        .output()
        .unwrap()
}

fn push(p: &Project, args: &[&str]) -> Output {
    push_with(p, args, "1", "20")
}

fn remote_refs(p: &Project) -> String {
    p.git(&["ls-remote", "origin"])
}

/// Start the hook alone, in its own process group, with one ref to push.
fn start_hook(p: &Project) -> Child {
    let head = p.git(&["rev-parse", "HEAD"]);
    let input = p.dir.path().join("refs");
    let zero = "0".repeat(40);
    fs::write(
        &input,
        format!("refs/heads/main {head} refs/heads/main {zero}\n"),
    )
    .unwrap();
    p.command(p.root().join(HOOK).to_str().unwrap())
        .args(["origin", "url"])
        .stdin(fs::File::open(input).unwrap())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap()
}

#[test]
fn a_good_commit_is_pushed_after_a_run_on_the_runner() {
    let p = project();
    let o = push(&p, &["-q", "origin", "main"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let head = p.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        calls(&p),
        [format!(
            "--label pre-push -- spillway-project check --rev {head}"
        )]
    );
    assert!(remote_refs(&p).contains(&head));
}

#[test]
fn a_bad_commit_is_refused_until_a_new_commit_fixes_it() {
    let p = project();
    p.write(AGENT, "changed\n");
    let bad = p.commit("bad");
    // An uncommitted fix does not help.
    p.write(AGENT, AGENT_TEXT);
    let o = push(&p, &["origin", "main"]);
    assert!(!o.status.success());
    let text = stderr(&o);
    assert!(
        text.contains(&format!("error: {AGENT}: managed_file_modified")),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "the check of commit {bad} failed on runner runner-1 (exit 1)"
        )),
        "{text}"
    );
    assert_eq!(remote_refs(&p), "");
    p.commit("fix");
    assert!(push(&p, &["origin", "main"]).status.success());
}

#[test]
fn the_status_of_the_run_is_propagated_without_a_local_fallback() {
    let p = project();
    for status in [1, 2, 3, 4, 124, 130] {
        answers(&p, &[&status.to_string()]);
        let o = start_hook(&p).wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(status), "{}", stderr(&o));
    }
    assert_eq!(calls(&p).len(), 6);
}

#[test]
fn an_absent_runner_is_waited_for() {
    let p = project();
    answers(&p, &["69", "69", "run"]);
    let o = push(&p, &["origin", "main"]);
    let text = stderr(&o);
    assert!(o.status.success(), "{text}");
    assert_eq!(calls(&p).len(), 3);
    assert_eq!(
        text.matches(
            "waiting for runner runner-1: no answer. Next try in 1 s, giving up after 20 s"
        )
        .count(),
        2,
        "{text}"
    );
    assert!(text.contains("Press Ctrl-C to stop"), "{text}");
}

#[test]
fn after_the_limit_the_push_fails_and_names_the_runner() {
    let p = project();
    answers(&p, &["69"; 20]);
    let o = push_with(&p, &["origin", "main"], "1", "2");
    assert!(!o.status.success());
    let text = stderr(&o);
    assert!(
        text.contains("error: runner runner-1 did not answer"),
        "{text}"
    );
    assert!(
        text.contains("retry the push from the Spillway interface or the command line"),
        "{text}"
    );
    assert!((2..=3).contains(&calls(&p).len()), "{:?}", calls(&p));
    assert_eq!(remote_refs(&p), "");
}

#[test]
fn an_interrupt_while_waiting_exits_130_at_once() {
    let p = project();
    // Ctrl-C reaches the whole group of processes; a program may signal the hook alone.
    for group in [true, false] {
        let _ = fs::remove_file(p.bin().join("calls"));
        answers(&p, &["69"; 20]);
        // Default delays: 30 s between two tries.
        let hook = start_hook(&p);
        let begin = Instant::now();
        while calls(&p).is_empty() {
            assert!(begin.elapsed() < Duration::from_secs(10), "no call");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        let pid = hook.id();
        let target = if group {
            format!("-{pid}")
        } else {
            pid.to_string()
        };
        let sent = Command::new("sh")
            .args(["-c", "kill -INT \"$1\"", "sh", &target])
            .status()
            .unwrap();
        assert!(sent.success());
        let o = hook.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(130), "{}", stderr(&o));
        assert!(stderr(&o).contains("interrupted, nothing was pushed"));
        assert!(begin.elapsed() < Duration::from_secs(15));
        assert_eq!(calls(&p).len(), 1);
    }
}

#[test]
fn every_pushed_commit_is_checked_once_and_deletions_are_skipped() {
    let p = project();
    let good = p.git(&["rev-parse", "HEAD"]);
    p.git(&["branch", "same"]);
    assert!(push(&p, &["origin", "main", "same"]).status.success());
    assert_eq!(calls(&p).len(), 1, "one commit, one check");

    p.git(&["checkout", "-q", "-b", "bad"]);
    p.write(AGENT, "changed\n");
    let bad = p.commit("bad");
    p.git(&["checkout", "-q", "main"]);
    p.write("README", "x");
    let next = p.commit("next");
    let o = push(&p, &["origin", "main", "bad"]);
    assert!(!o.status.success());
    let log = calls(&p).join("\n");
    assert!(log.contains(&bad) && log.contains(&next), "{log}");
    let refs = remote_refs(&p);
    assert!(refs.contains(&good) && !refs.contains(&next) && !refs.contains(&bad));

    let before = calls(&p).len();
    assert!(push(&p, &["origin", "--delete", "same"]).status.success());
    assert_eq!(calls(&p).len(), before);
}

#[test]
fn a_missing_queue_client_blocks_the_push() {
    let p = project();
    fs::remove_file(p.bin().join("runq-remote")).unwrap();
    let o = push(&p, &["origin", "main"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("runq-remote is not installed"));
    assert_eq!(remote_refs(&p), "");
}

#[test]
fn the_test_delays_can_only_shorten_the_real_ones() {
    let p = project();
    answers(&p, &["69", "run"]);
    let mut hook = p.command("sh");
    // Replace sleep to see the pause without waiting for it.
    p.write_executable(&p.bin().join("sleep"), "#!/bin/sh\nexit 0\n");
    let head = p.git(&["rev-parse", "HEAD"]);
    let o = hook
        .args([
            "-c",
            "echo \"r $1 r 0\" | .spillway/hooks/pre-push",
            "sh",
            &head,
        ])
        .env("SPILLWAY_TEST_HOOK_INTERVAL", "9999")
        .env("SPILLWAY_TEST_HOOK_LIMIT", "99999")
        .output()
        .unwrap();
    let text = stderr(&o);
    assert_eq!(o.status.code(), Some(0), "{text}");
    assert!(
        text.contains("Next try in 30 s, giving up after 3600 s"),
        "{text}"
    );
}

#[test]
fn the_runner_is_named_from_the_new_settings_then_the_former_ones() {
    let p = project();
    p.git(&["config", "--unset", "runq.host"]);
    let conf = p.dir.path().join("runq-config");
    let named = |file: &str, env: &[(&str, &str)]| {
        fs::write(&conf, file).unwrap();
        answers(&p, &["7"]);
        let out = p
            .command("git")
            .args(["push", "origin", "HEAD:main"])
            .env("SPILLWAY_RUNQ_CONFIG", &conf)
            .envs(env.iter().copied())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        let (_, rest) = text.split_once("failed on runner ").unwrap();
        rest.split_once(" (exit 7)").unwrap().0.to_string()
    };
    let both = "RUNQ_HOST=former\nSPILLWAY_RUNQ_HOST=new\n";
    assert_eq!(named("SPILLWAY_RUNQ_HOST='new'\n", &[]), "new");
    assert_eq!(named("RUNQ_HOST=former\n", &[]), "former");
    assert_eq!(named(both, &[]), "new");
    assert_eq!(named("", &[]), "(no name configured)");
    assert_eq!(named(both, &[("RUNQ_HOST", "env")]), "env");
    let env = [("RUNQ_HOST", "env"), ("SPILLWAY_RUNQ_HOST", "env-new")];
    assert_eq!(named(both, &env), "env-new");
}
