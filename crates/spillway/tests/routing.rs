//! End-to-end tests of `spillway routing show` and `check`, against the built binary.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");
const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../spillway-routing/examples/routing.toml"
);

fn run(args: &[&str], env: &[(&str, &Path)]) -> Output {
    let mut command = Command::new(BIN);
    command.arg("routing").args(args).env_clear();
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("the binary runs")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("UTF-8")
}

fn parsed(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).expect("stdout is one JSON object")
}

/// A matrix file with `content`, in a folder removed with the returned guard.
fn file(content: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("routing.toml");
    std::fs::write(&path, content).unwrap();
    let path = path.to_str().unwrap().to_string();
    (dir, path)
}

#[test]
fn check_accepts_the_example() {
    let o = run(&["check", "--file", EXAMPLE], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(text(&o.stdout).starts_with("valid: "));
    assert!(text(&o.stdout).ends_with("(levels: 5, models: 7)\n"));
    assert!(o.stderr.is_empty());

    let json = parsed(&run(&["check", "--json", "--file", EXAMPLE], &[]));
    assert_eq!((&json["ok"], &json["models"]), (&json!(true), &json!(7)));
}

#[test]
fn show_lists_free_first_and_says_everything_in_words() {
    let o = run(&["show", "--level", "2", "--file", EXAMPLE], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    let lines: Vec<Vec<&str>> = out
        .lines()
        .take(3)
        .map(|l| l.split_whitespace().collect())
        .collect();
    assert_eq!(lines[0][..4], ["LEVEL", "LANE", "ORDER", "MODEL"]);
    assert_eq!(
        lines[1],
        [
            "2",
            "agent",
            "1",
            "provider-a/example-medium-free@1",
            "provider-a",
            "free",
            "not",
            "required",
            "not",
            "allowed"
        ]
    );
    assert_eq!(lines[2][3], "provider-b/example-medium@1");
    assert!(!out.contains('\u{1b}'));
    assert!(out.contains("projects: example-project\n"));
    assert!(out.contains("agent roles: project-lead, review-release\n"));
}

#[test]
fn show_json_filters_by_level_and_lane() {
    let o = run(
        &["show", "--json", "--lane", "single", "--file", EXAMPLE],
        &[],
    );
    let json = parsed(&o);
    assert_eq!(json["contract"], 1);
    assert_eq!(
        json["models"],
        json!([{"level": 3, "lane": "single", "order": 1, "id": "provider-c/example-single@1",
                "provider": "provider-c", "access": "free", "validation": false,
                "private_code": false}])
    );
    assert_eq!(json["levels"].as_array().unwrap().len(), 5);
    assert_eq!(json["levels"][4]["validation"], true);

    let o = run(
        &[
            "show", "--level", "1", "--lane", "single", "--file", EXAMPLE,
        ],
        &[],
    );
    assert!(text(&o.stdout).starts_with("No model matches.\n"));
}

#[test]
fn an_invalid_matrix_exits_2_with_every_problem() {
    let bad = std::fs::read_to_string(EXAMPLE)
        .unwrap()
        .replace("max_failures = 2", "max_failures = 0")
        .replace("validation = true\n", "");
    let (_dir, path) = file(&bad);
    for command in ["check", "show"] {
        let o = run(&[command, "--file", &path], &[]);
        assert_eq!(o.status.code(), Some(2), "{command}");
        assert!(o.stdout.is_empty());
        let err = text(&o.stderr);
        assert_eq!(err.lines().count(), 2, "{err}");
        assert!(err.contains("max_failures") && err.contains("validation = true"));
    }
    let o = run(&["check", "--json", "--file", &path], &[]);
    assert_eq!(o.status.code(), Some(2));
    let json = parsed(&o);
    assert_eq!(json["ok"], false);
    assert_eq!(json["problems"].as_array().unwrap().len(), 2);
}

#[test]
fn a_syntax_error_gives_the_line_without_copying_it() {
    let (_dir, path) = file("format = 1\nkey = \"secret-value\n");
    let o = run(&["check", "--file", &path], &[]);
    assert_eq!(o.status.code(), Some(2));
    let err = text(&o.stderr);
    assert!(err.contains("routing.toml:2: "), "{err}");
    assert!(!err.contains("secret-value"), "{err}");
}

#[cfg(unix)]
#[test]
fn the_default_path_follows_xdg_then_home() {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["spillway", ".config/spillway"] {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        std::fs::copy(EXAMPLE, dir.path().join(folder).join("routing.toml")).unwrap();
    }
    for name in ["XDG_CONFIG_HOME", "HOME"] {
        let o = run(&["check"], &[(name, dir.path())]);
        assert_eq!(o.status.code(), Some(0), "{name}: {}", text(&o.stderr));
    }
    let o = run(&["check"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(text(&o.stderr).contains("--file"));
}

#[test]
fn missing_file_and_usage_errors_exit_2() {
    for args in [
        &["check", "--file", "/no/such/routing.toml"][..],
        &["show", "--level", "9", "--file", EXAMPLE],
        &["show", "--level", "x"],
        &["show", "--lane", "both"],
        &["check", "--level", "1"],
        &["check", "--file"],
        &["pick"],
        &[],
    ] {
        let o = run(args, &[]);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}");
        assert!(!o.stderr.is_empty(), "{args:?}");
    }
    let message = run(&[], &[]).stderr;
    for command in ["show", "check", "review", "proposals", "schedule"] {
        assert!(text(&message).contains(command), "{command}");
    }
    let o = run(&["--help"], &[]);
    assert_eq!(o.status.code(), Some(0));
    assert!(text(&o.stdout).contains("Usage: spillway routing"));
}
