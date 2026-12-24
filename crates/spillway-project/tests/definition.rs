//! Integration tests of the definition validation, through the public API only.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use spillway_project::definition::{
    render_for_model, render_human, validate_project, validate_toml, Level, Problem, Severity,
};

const FILE: &str = ".spillway/project.toml";

fn fixtures(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/definition")
        .join(kind)
}

fn fixture(name: &str) -> String {
    fs::read_to_string(fixtures("valid").join(name)).unwrap()
}

/// A new, empty project directory for one test.
fn project(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("definition-{name}"));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join(".spillway")).unwrap();
    root
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(["-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn codes(problems: &[Problem], severity: Severity) -> Vec<&str> {
    problems
        .iter()
        .filter(|p| p.severity == severity)
        .map(|p| p.code.as_str())
        .collect()
}

/// Each fixture starts with `#! level <level>`, then one line per expected error, in order:
/// `#! <code> <line, 0 for none> <pointer> <part of the message>`.
#[test]
fn each_invalid_fixture_gives_exactly_its_expected_errors() {
    let mut count = 0;
    for entry in fs::read_dir(fixtures("invalid")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).unwrap();
        let mut header = text.lines().map_while(|line| line.strip_prefix("#! "));
        let level = match header.next() {
            Some("level draft") => Level::Draft,
            Some("level final") => Level::Final,
            other => panic!("{name}: bad header {other:?}"),
        };
        let expected: Vec<Vec<&str>> = header.map(|line| line.splitn(4, ' ').collect()).collect();
        let problems = validate_toml(FILE, &text, level);
        let errors: Vec<&Problem> = problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .collect();
        assert_eq!(errors.len(), expected.len(), "{name}: {errors:#?}");
        for (error, want) in errors.iter().zip(&expected) {
            assert_eq!(error.code, want[0], "{name}");
            assert_eq!(
                error.line.unwrap_or(0).to_string(),
                want[1],
                "{name}: line of {error:?}"
            );
            assert_eq!(error.pointer, want[2].trim_end_matches('/'), "{name}");
            assert!(error.message.contains(want[3]), "{name}: {error:?}");
            assert!(!error.hint.is_empty(), "{name}");
            assert_eq!(error.file, FILE, "{name}");
        }
        count += 1;
    }
    assert!(count > 70, "only {count} fixtures found");
}

#[test]
fn spec_examples_are_valid_drafts() {
    for name in ["minimal.toml", "full.toml"] {
        assert_eq!(validate_toml(FILE, &fixture(name), Level::Draft), []);
    }
}

#[test]
fn spec_examples_at_the_final_level() {
    assert_eq!(
        validate_toml(FILE, &fixture("minimal.toml"), Level::Final),
        []
    );
    let problems = validate_toml(FILE, &fixture("full.toml"), Level::Final);
    let mut errors = codes(&problems, Severity::Error);
    errors.sort_unstable();
    assert_eq!(
        errors,
        [
            "definition_undecided",
            "definition_undecided",
            "open_questions_pending"
        ]
    );
    // podman (up and down) and npx are names looked up in PATH.
    assert_eq!(
        codes(&problems, Severity::Warning),
        ["command_unverified"; 3]
    );
}

#[test]
fn spec_examples_match_the_spec() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../specs/spec-project-definition.md");
    let spec = fs::read_to_string(spec).unwrap();
    for name in ["minimal.toml", "full.toml"] {
        assert!(
            spec.contains(&format!("```toml\n{}```", fixture(name))),
            "{name} differs"
        );
    }
}

#[test]
fn missing_definition() {
    let root = project("missing");
    let problems = validate_project(&root, Level::Draft);
    assert_eq!(codes(&problems, Severity::Error), ["definition_missing"]);
    assert_eq!(problems[0].file, FILE);

    write(&root, ".spillway/project.json", "{}");
    let problems = validate_project(&root, Level::Draft);
    assert_eq!(codes(&problems, Severity::Error), ["definition_missing"]);
    assert!(problems[0].hint.contains("convert"), "{problems:?}");
}

#[test]
fn stray_json_is_ambiguous_and_the_toml_is_still_checked() {
    let root = project("ambiguous");
    write(&root, FILE, "schema_version = 1\nlanguages = [\"C\"]\n");
    write(&root, ".spillway/project.json", "{}");
    let problems = validate_project(&root, Level::Draft);
    assert_eq!(
        codes(&problems, Severity::Error),
        ["definition_ambiguous", "schema_violation"]
    );
    assert!(problems[0].hint.contains("delete"));
}

#[test]
fn size_limit_is_exact() {
    let mut text = fixture("minimal.toml");
    text.push('#');
    text.push_str(&"x".repeat(64 * 1024 - text.len()));
    let root = project("size");
    write(&root, FILE, &text);
    assert_eq!(validate_toml(FILE, &text, Level::Draft), []);
    assert_eq!(validate_project(&root, Level::Draft), []);
    text.push('x');
    write(&root, FILE, &text);
    for problems in [
        validate_toml(FILE, &text, Level::Draft),
        validate_project(&root, Level::Draft),
    ] {
        assert_eq!(codes(&problems, Severity::Error), ["definition_too_large"]);
    }
}

#[test]
fn unreadable_definitions() {
    let root = project("directory");
    fs::create_dir(root.join(FILE)).unwrap();
    let problems = validate_project(&root, Level::Draft);
    assert_eq!(codes(&problems, Severity::Error), ["io_error"]);

    let root = project("not-utf8");
    fs::write(root.join(FILE), b"schema_version = 1 # \xff").unwrap();
    let problems = validate_project(&root, Level::Draft);
    assert_eq!(
        codes(&problems, Severity::Error),
        ["definition_parse_error"]
    );
}

#[test]
fn files_are_checked_in_the_repository_and_nothing_is_executed() {
    let root = project("files");
    git(&root, &["init", "--quiet"]);
    let definition = r#"schema_version = 1
languages = ["C"]

[project]
name = "demo-lib"

[workspace]
up = ["scripts/tracked.sh"]
down = ["./scripts/untracked.sh"]

[tests]
unit = { tool = "make", command = ["scripts/absent.sh"] }
e2e = { tool = "touch", command = ["touch", "marker"] }

[agents]
fixer = { enabled = true, overlay = "docs/present.md" }
qa-back = { enabled = true, overlay = "docs/absent.md" }

[runs]
env_template = ".env.example"
image = "docker.io/library/node@sha256:0000000000000000000000000000000000000000000000000000000000000000"
"#;
    write(&root, FILE, definition);
    let script = "#!/bin/sh\ntouch marker\n";
    write(&root, "scripts/tracked.sh", script);
    write(&root, "docs/present.md", "Notes.\n");
    write(
        &root,
        ".env.example",
        "NODE_ENV=test\nDB_PASSWORD=changeme\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let executable = fs::Permissions::from_mode(0o755);
        fs::set_permissions(root.join("scripts/tracked.sh"), executable).unwrap();
    }
    for version in ["2", "4"] {
        let _ = fs::remove_file(root.join("scripts/untracked.sh"));
        git(&root, &["add", "."]);
        git(&root, &["update-index", "--index-version", version]);
        write(&root, "scripts/untracked.sh", script);
        let problems = validate_project(&root, Level::Final);
        let found: Vec<_> = problems
            .iter()
            .map(|p| (p.code.as_str(), p.pointer.as_str(), p.line.unwrap()))
            .collect();
        assert_eq!(
            found,
            [
                ("command_not_found", "/workspace/down/0", 9),
                ("command_not_found", "/tests/unit/command/0", 12),
                ("command_unverified", "/tests/e2e/command/0", 13),
                ("file_not_found", "/agents/qa-back/overlay", 17),
                ("secret_suspected", "/runs/env_template", 2),
            ],
            "index version {version}"
        );
        let warning = problems.last().unwrap();
        assert_eq!(warning.file, ".env.example");
        assert!(!warning.message.contains("changeme"));
    }
    assert!(!root.join("marker").exists());
    assert!(!root.join("scripts/marker").exists());
}

#[test]
fn tracked_files_of_a_worktree_and_of_a_sha256_repository() {
    let mut text = fixture("minimal.toml");
    text.push_str("[workspace]\nup = [\"./up.sh\"]\ndown = [\"./untracked.sh\"]\n");
    for format in ["sha1", "sha256"] {
        let main = project(&format!("main-{format}"));
        let init = format!("--object-format={format}");
        git(&main, &["init", "--quiet", &init]);
        write(&main, FILE, &text);
        write(&main, "up.sh", "");
        git(&main, &["add", "."]);
        let identity = [
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
        ];
        git(
            &main,
            &[&identity[..], &["commit", "--quiet", "-m", "x"]].concat(),
        );
        let linked = project(&format!("linked-{format}"));
        fs::remove_dir_all(&linked).unwrap();
        let path = linked.to_str().unwrap();
        git(&main, &["worktree", "add", "--quiet", "--detach", path]);
        for root in [&main, &linked] {
            write(root, "untracked.sh", "");
            let problems = validate_project(root, Level::Final);
            assert_eq!(problems.len(), 1, "{format} {root:?}: {problems:?}");
            assert_eq!(problems[0].code, "command_not_found");
            assert_eq!(problems[0].pointer, "/workspace/down/0");
        }
    }
}

#[test]
fn without_a_repository_tracking_is_unverified() {
    let root = project("no-repository");
    let mut text = fixture("minimal.toml");
    text.push_str("[workspace]\nup = [\"scripts/up.sh\"]\ndown = [\"scripts/absent.sh\"]\n");
    write(&root, FILE, &text);
    write(&root, "scripts/up.sh", "");
    let problems = validate_project(&root, Level::Final);
    assert_eq!(codes(&problems, Severity::Warning), ["command_unverified"]);
    assert_eq!(codes(&problems, Severity::Error), ["command_not_found"]);
}

#[cfg(unix)]
#[test]
fn links_out_of_the_project_are_not_followed() {
    let outside = project("link-target");
    write(&outside, "env", "DB_PASSWORD=changeme\n");
    let root = project("link");
    std::os::unix::fs::symlink(outside.join("env"), root.join("env.example")).unwrap();
    let mut text = fixture("minimal.toml");
    text.push_str("[runs]\nenv_template = \"env.example\"\n");
    write(&root, FILE, &text);
    let problems = validate_project(&root, Level::Final);
    assert_eq!(codes(&problems, Severity::Error), ["file_not_found"]);
    assert_eq!(codes(&problems, Severity::Warning), [""; 0]);
}

/// None of these may panic, exhaust the stack or take long, and their reports stay bounded.
#[test]
fn hostile_input() {
    const MAX: usize = 64 * 1024;
    let filled = |start: &str, unit: &str, end: &str| {
        let count = (MAX - start.len() - end.len()) / unit.len();
        format!("{start}{}{end}", unit.repeat(count))
    };
    let dotted = ["a"; 78].join(".");
    let long_key = "k".repeat(30_000);
    let mut many_keys = format!("schema_version = 1\n[agents.{long_key}]\n");
    let mut index = 0;
    while many_keys.len() < MAX - 20 {
        many_keys.push_str(&format!("k{index}=1\n"));
        index += 1;
    }
    let inputs = [
        String::new(),
        "\0".into(),
        "\u{feff}".into(),
        filled("a = ", "[", ""),
        filled("a = ", "{a=", ""),
        filled("a = ", "]", ""),
        filled("", "[", ""),
        filled("", "a.", "a = 1"),
        filled("[", "a.", "a]"),
        filled("[[", "a.", "a]]"),
        filled("", "[[a]]\n", ""),
        filled("a = [", "[],", "]"),
        filled("", &format!("{{{dotted} = "), ""),
        filled(&format!("{dotted} = "), &format!("{{{dotted} = "), ""),
        filled("languages = [", "1,", "]"),
        filled("languages = [", "\"to-be-decided\",", "]"),
        filled("schema_version = 1\n", "x", " = 1"),
        filled("a = \"", "\\u0000", "\""),
        filled("a = '''", "é", "'''"),
        filled("a = \"", "eyJh4x", "\""),
        filled("a = \"", "://a:b@", "\""),
        filled("a = \"", "ghp_", "\""),
        many_keys,
    ];
    let start = Instant::now();
    for (index, text) in inputs.iter().enumerate() {
        assert!(text.len() <= MAX);
        let problems = validate_toml(FILE, text, Level::Final);
        assert!(!problems.is_empty(), "input {index}");
        assert!(problems.len() <= 400, "input {index}: {}", problems.len());
        let size = render_human(&problems).len() + render_for_model(&problems).len();
        assert!(size < 1024 * 1024, "input {index}: {size} bytes");
    }
    // Generous, for a slow machine and a debug build.
    assert!(
        start.elapsed() < Duration::from_secs(60),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_long_report_says_what_it_leaves_out() {
    let text = format!(
        "schema_version = 1\nlanguages = [{}]\n[project]\nname = \"demo-lib\"\n",
        "1,".repeat(1000)
    );
    let problems = validate_toml(FILE, &text, Level::Draft);
    assert_eq!(problems.len(), 200);
    // 1000 wrong items, plus maxItems and uniqueItems.
    let last = &problems.last().unwrap().message;
    assert!(
        last.ends_with("(and 802 more problems, not listed)"),
        "{last}"
    );
}

#[test]
fn terminal_sequences_in_keys_are_escaped() {
    let text = format!(
        "\"\\u001b[31mred\\nforged: error\\u202e\" = 1\n{}",
        fixture("minimal.toml")
    );
    let problems = validate_toml(FILE, &text, Level::Draft);
    assert_eq!(problems.len(), 1);
    for output in [render_human(&problems), render_for_model(&problems)] {
        assert!(!output.contains(['\u{1b}', '\u{202e}']), "{output:?}");
        assert!(!output.contains("\nforged"), "{output:?}");
    }
}
