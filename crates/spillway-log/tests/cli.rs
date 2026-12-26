//! End-to-end tests of `spillway-log`, run against the built binary with a throwaway home.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-log");

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        Home(tempfile::tempdir().unwrap())
    }

    fn matrix(&self, text: &str) {
        let folder = self.0.path().join(".config/spillway");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("routing.toml"), text).unwrap();
    }

    fn journal(&self) -> PathBuf {
        self.0.path().join(".local/state/spillway/attempts.jsonl")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("HOME", self.0.path())
            .env("APPDATA", self.0.path().join(".config"));
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("the binary runs")
    }

    /// Run a command that must succeed; its standard output.
    #[track_caller]
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert_eq!(o.status.code(), Some(0), "{args:?}: {}", stderr(&o));
        String::from_utf8(o.stdout).unwrap()
    }

    #[track_caller]
    fn refused(&self, args: &[&str]) -> String {
        let before = fs::read(self.journal()).ok();
        let o = self.run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", stderr(&o));
        assert!(o.stdout.is_empty(), "{args:?}");
        assert_eq!(fs::read(self.journal()).ok(), before, "{args:?} wrote");
        stderr(&o)
    }

    fn start(&self) -> String {
        self.ok(&START).trim().to_string()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(args)).expect("JSON")
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const START: [&str; 19] = [
    "start",
    "--task",
    "T1",
    "--repo",
    "acme/demo",
    "--type",
    "code",
    "--level",
    "2",
    "--model",
    "acme/model-a@1",
    "--agent",
    "dev-back",
    "--language",
    "rust",
    "--lane",
    "agent",
    "--picked-by",
    "matrix",
];

/// `START` with the value of one option replaced.
fn start_with(option: &str, value: &'static str) -> Vec<&'static str> {
    let mut args = START.to_vec();
    let at = args.iter().position(|a| *a == option).unwrap();
    args[at + 1] = value;
    args
}

fn finish(id: &str) -> Vec<&str> {
    vec![
        "finish",
        id,
        "--outcome",
        "done",
        "--tests-first-pass",
        "yes",
        "--attempts",
        "1",
        "--escalated",
        "no",
        "--tokens-in",
        "1200",
        "--tokens-out",
        "unknown",
    ]
}

fn review<'a>(id: &'a str, verdict: &'a str) -> [&'a str; 6] {
    [
        "review",
        id,
        "--verdict",
        verdict,
        "--reviewer",
        "acme/model-b@2",
    ]
}

#[test]
fn version_and_help() {
    let home = Home::new();
    assert_eq!(
        home.ok(&["--version"]),
        format!("spillway-log {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(home.ok(&["--help"]).starts_with("spillway-log: "));
    assert!(home.ok(&[]).contains("Usage:"));
}

#[test]
fn start_finish_review_show() {
    let home = Home::new();
    let id = home.start();
    assert!(home.ok(&["show", &id]).contains("(not finished)"));
    assert_eq!(home.ok(&finish(&id)), "");
    home.ok(&review(&id, "changes"));
    home.ok(&review(&id, "accepted"));

    let shown = home.json(&["show", &id, "--json"]);
    assert_eq!(shown["id"], id.as_str());
    assert_eq!(shown["type"], "code");
    assert_eq!(shown["level"], 2);
    assert_eq!(shown["finish"]["tokens_in"], 1200);
    assert_eq!(shown["finish"]["tokens_out"], "unknown");
    assert_eq!(shown["finish"]["tests_first_pass"], true);
    assert_eq!(shown["reviews"].as_array().unwrap().len(), 2);
    assert_eq!(shown["verdict"], "accepted");
    assert!(shown["duration_seconds"].as_i64().unwrap() >= 0);

    let text = home.ok(&["show", &id]);
    assert!(text.contains("TOKENS OUT        unknown"), "{text}");
    assert!(!text.contains('\u{1b}'));

    let journal = fs::read_to_string(home.journal()).unwrap();
    assert_eq!(journal.lines().count(), 4);
    assert!(journal.lines().all(|l| l.starts_with(r#"{"v":1,"#)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(home.journal()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn approve_refuses_a_secret_and_never_repeats_it() {
    let home = Home::new();
    let token = format!("ghp_{}", "0123456789abcdefABCDEF");
    let approve = [
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "5",
    ];
    for (by, reason) in [("Jane Doe", token.as_str()), (token.as_str(), "secrets")] {
        let error = home.refused(&[&approve[..], &["--by", by, "--reason", reason]].concat());
        assert!(error.contains("secret"), "{error}");
        assert!(!error.contains(&token[..8]), "{error}");
    }
    // A header starts with dashes: the `=` form carries it to the check.
    let key = "--reason=-----BEGIN OPENSSH PRIVATE KEY-----";
    let error = home.refused(&[&approve[..], &["--by", "me", key]].concat());
    assert!(!error.contains("OPENSSH"), "{error}");
    // Real identifiers of this journal are ordinary words.
    let first = home.ok(&[&approve[..], &["--by", "me"]].concat());
    let attempt = home.start();
    let reason = format!("after {attempt} and {}", first.trim());
    home.ok(&[&approve[..], &["--by", "me", "--reason", &reason]].concat());
}

#[test]
fn approve_escalate_chain() {
    let home = Home::new();
    let first = home.start();
    let approval = home
        .ok(&[
            "approve",
            "--task",
            "T1",
            "--repo",
            "acme/demo",
            "--level",
            "5",
            "--by",
            "Jane Doe",
            "--reason",
            "secrets",
        ])
        .trim()
        .to_string();
    assert!(approval.starts_with("apr-"));

    let mut escalated = start_with("--level", "5");
    escalated.extend(["--escalated-from", &first, "--approval", &approval]);
    let second = home.ok(&escalated).trim().to_string();

    let chain = home.json(&["chain", "T1", "--json"]);
    let ids: Vec<&str> = chain["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&first.as_str()) && ids.contains(&second.as_str()));
    assert!(ids.is_sorted());
    assert!(home.ok(&["chain", "T1"]).contains("ESCALATED FROM"));
    assert!(home.ok(&["chain", "T2"]).starts_with("No attempt"));

    // References of another task, or above the approved level.
    let mut other = start_with("--task", "T2");
    other.extend(["--escalated-from", &first]);
    home.refused(&other);
    let mut other = start_with("--task", "T2");
    other.extend(["--approval", &approval]);
    home.refused(&other);
    let mut above = start_with("--level", "6");
    above.extend(["--approval", &approval]);
    home.refused(&above);
}

#[test]
fn invalid_input_exits_2_and_writes_nothing() {
    let home = Home::new();
    for (option, value) in [
        ("--task", "a b"),
        ("--repo", "demo"),
        ("--type", "review"),
        ("--level", "0"),
        ("--level", "100"),
        ("--level", "N2"),
        ("--model", "model-a"),
        ("--agent", "boss"),
        ("--language", "Rust"),
        ("--lane", "both"),
        ("--picked-by", "me"),
    ] {
        home.refused(&start_with(option, value));
    }
    home.refused(&START[..START.len() - 2]);
    home.refused(&["start", "--prompt", "hello"]);
    home.refused(&["stats", "--level", "0"]);
    home.refused(&["stats", "--agent", "boss"]);
    home.refused(&["stats", "--since", "today"]);
    home.refused(&["stats", "--lane", "agent"]);
    home.refused(&["stats", "--file", "nowhere.jsonl"]);
    assert!(!home.journal().exists(), "a refusal creates nothing");

    let secret = start_with("--model", "hunter2\u{1b}[2J");
    let message = home.refused(&secret);
    assert!(
        !message.contains("hunter2") && !message.contains('\u{1b}'),
        "{message}"
    );

    home.refused(&finish("unknown-id"));
    let id = home.start();
    home.refused(&finish("unknown-id"));
    home.refused(&review("unknown-id", "accepted"));
    home.refused(&review(&id, "fine"));
    home.refused(&["show", "unknown-id"]);
    home.ok(&finish(&id));
    home.refused(&finish(&id));
    home.refused(&["show", &id, "--file", "x"]);
}

#[test]
fn concurrent_starts_give_twenty_valid_lines() {
    let home = Home::new();
    let children: Vec<_> = (0..20)
        .map(|_| {
            home.command(&START)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut ids: Vec<String> = children
        .into_iter()
        .map(|child| {
            let o = child.wait_with_output().unwrap();
            assert!(o.status.success(), "{}", stderr(&o));
            String::from_utf8(o.stdout).unwrap().trim().to_string()
        })
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 20);
    let journal = fs::read_to_string(home.journal()).unwrap();
    assert_eq!(journal.lines().count(), 20);
    for line in journal.lines() {
        let value: Value = serde_json::from_str(line).unwrap();
        assert!(ids.iter().any(|id| value["id"] == id.as_str()));
    }
}

#[test]
fn a_corrupt_line_is_reported_kept_and_skipped() {
    let home = Home::new();
    let first = home.start();
    // A cut write: no final newline.
    let mut journal = fs::read(home.journal()).unwrap();
    journal.extend_from_slice(b"\xff{\"v\":1,\"event\":\"st");
    fs::write(home.journal(), &journal).unwrap();

    let second = home.start();
    let after = fs::read(home.journal()).unwrap();
    assert!(after.starts_with(&journal), "nothing is rewritten");

    for id in [&first, &second] {
        let o = home.run(&["show", id]);
        assert!(o.status.success());
        assert!(
            stderr(&o).contains("journal line 2 ignored"),
            "{}",
            stderr(&o)
        );
    }
}

#[test]
fn a_forged_line_cannot_reach_the_terminal() {
    let home = Home::new();
    let id = home.start();
    let journal = fs::read_to_string(home.journal()).unwrap();
    let forged = journal.replace("acme/demo", "acme/\\u001b[2J");
    fs::write(home.journal(), forged).unwrap();
    let o = home.run(&["show", &id]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!stderr(&o).contains('\u{1b}'));
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_the_journal_is_refused() {
    let home = Home::new();
    let target = home.0.path().join("elsewhere");
    fs::write(&target, "").unwrap();
    fs::create_dir_all(home.journal().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, home.journal()).unwrap();
    let o = home.run(&START);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(fs::read(&target).unwrap(), b"");
}

#[test]
fn stats_of_a_scripted_history() {
    let home = Home::new();
    assert_eq!(home.ok(&["stats"]), "No attempt matches.\n");
    assert!(!home.journal().exists(), "reading creates nothing");

    let first = home.start();
    home.ok(&finish(&first));
    home.ok(&review(&first, "accepted"));
    let second = home.start();
    let mut quota = finish(&second);
    quota[3] = "quota";
    home.ok(&quota);

    let stats = home.json(&["stats", "--json"]);
    let cell = &stats["cells"][0];
    assert_eq!(cell["model"], "acme/model-a@1");
    assert_eq!(cell["started"], 2);
    assert_eq!(cell["attempts"], 1);
    assert_eq!(cell["successes"], 1);
    assert_eq!(cell["success_rate"], 1.0);
    assert!(cell["success_interval"]["low"].as_f64().unwrap() > 0.2);
    assert_eq!(cell["tokens_median"], Value::Null);
    assert_eq!(cell["tokens_unknown"], 1);
    assert_eq!(cell["unavailability"], 0.5);

    let table = home.ok(&["stats", "--level", "2", "--type", "code"]);
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 2, "{table}");
    assert!(lines[0].starts_with("AGENT"), "{table}");
    assert!(lines[1].contains("100% (1/1)"), "{table}");
    assert!(lines[1].contains("50% (1/2)"), "{table}");
    assert!(!table.contains('\u{1b}'));
    assert_eq!(
        home.ok(&["stats", "--since", "2999-01-01"]),
        "No attempt matches.\n"
    );

    // The same journal collected twice, and one from another machine.
    let other = Home::new();
    let third = other.start();
    other.ok(&finish(&third));
    let (mine, theirs) = (home.journal(), other.journal());
    let (mine, theirs) = (mine.to_str().unwrap(), theirs.to_str().unwrap());
    let merged = home.json(&[
        "stats", "--file", mine, "--file", theirs, "--file", mine, "--json",
    ]);
    assert_eq!(merged["cells"][0]["started"], 3);
    assert_eq!(merged["cells"][0]["attempts"], 2);
    assert_eq!(merged["cells"][0]["unreviewed"], 1);
}

/// Two levels, the second one needing validation.
const MATRIX: &str = r#"
format = 1
[[levels]]
number = 1
meaning = "low"
[[levels]]
number = 2
meaning = "high"
[[models]]
id = "acme/model-a@1"
provider = "acme"
access = "free"
level = 1
[[models]]
id = "acme/top@1"
provider = "acme"
access = "subscription"
level = 2
validation = true
[projects.own]
default_level_5 = true
"#;

#[test]
fn a_matrix_refuses_undeclared_levels() {
    let home = Home::new();
    home.matrix(MATRIX);
    home.ok(&start_with("--level", "1"));
    let message = home.refused(&start_with("--level", "3"));
    assert!(message.contains("levels 1 to 2"), "{message}");
    home.refused(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "3",
        "--by",
        "me",
    ]);
    home.ok(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "2",
        "--by",
        "me",
    ]);
}

#[test]
fn the_top_level_needs_an_approval_or_a_default() {
    let home = Home::new();
    home.matrix(MATRIX);
    // Asked by the level, or carried by the model.
    let top_level = start_with("--level", "2");
    let mut top_model = start_with("--level", "1");
    top_model[10] = "acme/top@1";
    for args in [&top_level, &top_model] {
        assert!(home.refused(args).contains("--approval is required"));
        let mut other = args.clone();
        other.extend(["--project", "other"]);
        home.refused(&other);
        let mut own = args.clone();
        own.extend(["--project", "own"]);
        let id = home.ok(&own);
        assert_eq!(home.json(&["show", id.trim(), "--json"])["project"], "own");
    }
    let mut by_role = top_level.clone();
    by_role[12] = "review-release";
    home.ok(&by_role);

    // An approval under the top level does not cover a model of it.
    let low = home.ok(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "1",
        "--by",
        "me",
    ]);
    let mut args = top_model.clone();
    args.extend(["--approval", low.trim()]);
    home.refused(&args);
    let high = home.ok(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "2",
        "--by",
        "me",
    ]);
    for base in [&top_level, &top_model] {
        let mut args = base.clone();
        args.extend(["--approval", high.trim()]);
        home.ok(&args);
    }
}

#[test]
fn an_unusable_matrix_refuses_and_no_matrix_changes_nothing() {
    let home = Home::new();
    home.ok(&start_with("--level", "9"));
    home.matrix("format = 9");
    home.refused(&START);
    home.refused(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "1",
        "--by",
        "me",
    ]);
    // Reading stays possible.
    home.ok(&["chain", "T1"]);
}

#[test]
fn an_approval_is_of_one_repository_and_one_task() {
    let home = Home::new();
    home.matrix(MATRIX);
    // The repository is part of the approval.
    home.refused(&["approve", "--task", "T1", "--level", "2", "--by", "me"]);
    home.refused(&[
        "approve", "--task", "T1", "--repo", "demo", "--level", "2", "--by", "me",
    ]);
    let id = home.ok(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "2",
        "--by",
        "me",
    ]);
    let mut args = start_with("--level", "2");
    args.extend(["--approval", id.trim()]);
    // New attempts of the task use it again, without a new approval.
    let first = home.ok(&args);
    let mut again = args.clone();
    again.extend(["--escalated-from", first.trim()]);
    home.ok(&again);
    for (option, value) in [("--repo", "acme/other"), ("--task", "T2")] {
        let mut other = start_with(option, value);
        other[8] = "2";
        other.extend(["--approval", id.trim()]);
        let message = home.refused(&other);
        assert!(message.contains("not an approval"), "{message}");
    }
}

#[test]
fn an_approval_without_a_repository_is_read_and_approves_nothing() {
    let home = Home::new();
    home.matrix(MATRIX);
    let old = r#"{"v":1,"event":"approve","id":"apr-old","at":"2026-12-22T10:00:00Z","task":"T1","level":2,"by":"me"}"#;
    fs::create_dir_all(home.journal().parent().unwrap()).unwrap();
    fs::write(home.journal(), format!("{old}\n")).unwrap();
    let mut args = start_with("--level", "2");
    args.extend(["--approval", "apr-old"]);
    let message = home.refused(&args);
    assert!(message.contains("names no repository"), "{message}");
    assert!(
        message.contains("spillway-log approve --task T1 --repo acme/demo --level 2"),
        "{message}"
    );
    // The line is still part of the journal.
    let id = home.ok(&[
        "approve",
        "--task",
        "T1",
        "--repo",
        "acme/demo",
        "--level",
        "2",
        "--by",
        "me",
    ]);
    let mut args = start_with("--level", "2");
    args.extend(["--approval", id.trim()]);
    let o = home.run(&args);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(!stderr(&o).contains("ignored"), "{}", stderr(&o));
}
