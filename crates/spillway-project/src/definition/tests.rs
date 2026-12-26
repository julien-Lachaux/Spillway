//! Unit tests of what the public API does not show directly. The rules themselves are covered by
//! the fixtures of `tests/definition.rs`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::files::parse_index;
use super::migrate::{migrate, Migration};
use super::*;

const FILE: &str = ".spillway/project.toml";
const MINIMAL: &str = include_str!("../../tests/fixtures/definition/valid/minimal.toml");
const FULL: &str = include_str!("../../tests/fixtures/definition/valid/full.toml");

fn tree(text: &str) -> Value {
    let document = source::Document::parse(text).ok().expect("valid TOML");
    let mut report = Report::new(FILE, None);
    document.to_tree(&mut report).expect("a JSON tree")
}

fn codes(problems: &[Problem]) -> Vec<&str> {
    problems.iter().map(|p| p.code.as_str()).collect()
}

// Schema.

#[test]
fn schema_is_valid_against_its_meta_schema() {
    jsonschema::draft202012::meta::validate(schema::schema()).expect("valid 2020-12 schema");
}

#[test]
fn every_schema_example_is_valid_against_its_subschema() {
    fn visit(node: &Value, at: &str, count: &mut usize) {
        match node {
            Value::Object(map) => {
                if let Some(examples) = map.get("examples").and_then(Value::as_array) {
                    let mut alone = node.clone();
                    // The subschema's `$ref`s point to the definitions of the whole schema.
                    alone["$defs"] = schema::schema()["$defs"].clone();
                    let validator = schema::compile(&alone);
                    for example in examples {
                        assert!(validator.is_valid(example), "{at}: {example}");
                        *count += 1;
                    }
                }
                for (key, child) in map {
                    visit(child, &format!("{at}/{key}"), count);
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    visit(child, &format!("{at}/{index}"), count);
                }
            }
            _ => {}
        }
    }
    let mut count = 0;
    visit(schema::schema(), "", &mut count);
    assert!(count > 25, "only {count} examples found");
}

// TOML form and JSON tree.

#[test]
fn toml_becomes_the_expected_tree() {
    assert_eq!(
        tree(MINIMAL),
        json!({ "schema_version": 1, "languages": ["C"], "project": { "name": "demo-lib" } })
    );
    assert_eq!(tree("a = 0x1F\nb = 1_000\nc = -2.5\nd = false"), {
        json!({ "a": 31, "b": 1000, "c": -2.5, "d": false })
    });
}

#[test]
fn toml_and_tree_give_the_same_problems() {
    let invalid = "schema_version = 1\nlanguages = []\nextra = 1\n[project]\nname = \"a b\"\n[runs.env]\nnode = \"x\"\n";
    for text in [MINIMAL, FULL, invalid] {
        for level in [Level::Draft, Level::Final] {
            let key = |p: &Problem| (p.pointer.clone(), p.code.clone(), p.message.clone());
            let mut from_toml: Vec<_> = validate_toml(FILE, text, level).iter().map(key).collect();
            let from_tree = validate_tree(FILE, &tree(text), level, &Context::default());
            assert!(from_tree.iter().all(|p| p.line.is_none()));
            let mut from_tree: Vec<_> = from_tree.iter().map(key).collect();
            from_toml.sort();
            from_tree.sort();
            assert_eq!(from_toml, from_tree);
        }
    }
}

#[test]
fn null_in_a_tree_is_refused() {
    let mut value = tree(MINIMAL);
    value["project"]["group"] = Value::Null;
    let problems = validate_tree(FILE, &value, Level::Draft, &Context::default());
    assert_eq!(codes(&problems), ["schema_violation"]);
    assert_eq!(problems[0].pointer, "/project/group");
    assert!(problems[0].message.contains("found null"));
    assert!(problems[0].hint.contains("leave"), "{problems:?}");
}

#[test]
fn a_tree_that_is_not_a_table_is_refused() {
    for value in [json!(null), json!([]), json!("text"), json!(1)] {
        for level in [Level::Draft, Level::Final] {
            let problems = validate_tree(FILE, &value, level, &Context::default());
            assert_eq!(codes(&problems), ["schema_violation"], "{value}");
        }
    }
}

#[test]
fn lines_of_every_kind_of_table() {
    let text = "a = 1\r\nb.c = 2\r\n\r\n[t]\r\nx = [\r\n  1,\r\n  { y = 2 },\r\n]\r\n[[l]]\r\n[[l]]\r\nz = 3\r\n[t.sub]\r\n\"d/e\" = 4\r\n";
    let document = source::Document::parse(text).ok().unwrap();
    for (path, line) in [
        ("a", 1),
        ("b", 2),
        ("b c", 2),
        ("t", 4),
        ("t x", 5),
        ("t x 0", 6),
        ("t x 1", 7),
        ("t x 1 y", 7),
        ("l", 9),
        ("l 0", 9),
        ("l 1", 10),
        ("l 1 z", 11),
        ("t sub", 12),
        ("t sub d/e", 13),
    ] {
        let path: Vec<String> = path.split(' ').map(String::from).collect();
        assert_eq!(document.line_of(&path), Some(line), "{path:?}");
    }
    assert_eq!(document.line_of(&[]), None);
    assert_eq!(document.line_of(&["t".into(), "none".into()]), None);
}

// Depth: the root table is level 1.

#[test]
fn depth_limit_is_exact() {
    let list = |levels: usize| format!("a = {}{}", "[".repeat(levels), "]".repeat(levels));
    let keys = |levels: usize| format!("{} = 1", vec!["a"; levels].join("."));
    let header = |levels: usize| format!("[{}]", vec!["a"; levels].join("."));
    let inline = |levels: usize| format!("a = {}1{}", "{a = ".repeat(levels), "}".repeat(levels));
    for (accepted, refused) in [
        (list(31), list(32)),
        (keys(32), keys(33)),
        (header(31), header(32)),
        (inline(31), inline(32)),
        (
            format!("[[a]]\n[{}]", ["a"; 30].join(".")),
            format!("[[a]]\n[{}]", ["a"; 31].join(".")),
        ),
    ] {
        let found = validate_toml(FILE, &accepted, Level::Draft);
        assert!(
            !codes(&found).contains(&"definition_too_deep"),
            "{accepted}: {found:?}"
        );
        let found = validate_toml(FILE, &refused, Level::Draft);
        assert_eq!(codes(&found), ["definition_too_deep"], "{refused}");
        assert!(found[0].line.is_some());
    }
}

#[test]
fn depth_limit_applies_to_trees() {
    let nested = |levels: usize| (1..levels).fold(json!({}), |inner, _| json!({ "a": inner }));
    let check = |value| validate_tree(FILE, &value, Level::Final, &Context::default());
    assert!(!codes(&check(nested(32))).contains(&"definition_too_deep"));
    assert_eq!(codes(&check(nested(33))), ["definition_too_deep"]);
}

// Output.

#[test]
fn human_output_follows_the_spec_format() {
    let text = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo-lib\"\n[workspace]\nup = [\"podman compose\"]\n[conventions]\nunit-tests = { enabled = true }\n";
    let output = render_human(&validate_toml(FILE, text, Level::Draft));
    assert_eq!(
        output,
        ".spillway/project.toml:0:/: error[schema_violation]: missing required field \"tests\", because conventions/unit-tests is enabled
  hint: declare tests.unit, or disable the convention
.spillway/project.toml:6:/workspace/up/0: error[schema_violation]: must match ^[^\\u0000\\s]+$ (rule: pattern)
  hint: the first item is the program to run, without spaces; e.g. [\"podman\",\"compose\",\"up\",\"--detach\",\"--build\"]
"
    );
}

#[test]
fn json_output_has_the_spec_keys() {
    let output = render_json(&validate_toml(FILE, "schema_version = 0", Level::Draft));
    let value: Value = serde_json::from_str(&output).unwrap();
    let object = value.as_object().unwrap();
    let mut keys: Vec<_> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["code", "hint", "line", "message", "pointer", "severity"]
    );
    assert_eq!(value["severity"], "error");
    assert_eq!(value["line"], 1);

    let output = render_json(&validate_toml(FILE, "", Level::Draft));
    let first: Value = serde_json::from_str(output.lines().next().unwrap()).unwrap();
    assert_eq!(first["pointer"], "");
    assert!(first.get("line").is_none());
}

#[test]
fn model_output_lists_the_fields_to_fix() {
    assert_eq!(render_for_model(&[]), "");
    let output = render_for_model(&validate_toml(FILE, FULL, Level::Final));
    assert!(output.starts_with("Your JSON is not valid. Fix only these fields:\n- /"));
    assert!(output.contains("- /tests/e2e/tool: definition_undecided: "));
    let warnings = output.find("Check these fields").expect("warnings apart");
    assert!(output.find("command_unverified").unwrap() > warnings);
}

#[test]
fn rejected_values_are_never_repeated() {
    let marker = "s3cr3t value";
    let text = format!(
        "schema_version = \"{marker}\"\nlanguages = \"{marker}\"\n[project]\nname = \"{marker}\"\nremote = \"{marker}\"\n[workspace]\nup = [\"{marker}\"]\ntimeout_seconds = \"{marker}\"\n[container]\nrequires = [\"{marker}\"]\n[agents.a]\nenabled = \"{marker}\"\noverlay = \"{marker}\"\n[runs.env]\nMY_TOKEN = \"{marker}\"\n[[open_questions]]\nfield = \"{marker}\"\n"
    );
    let problems = validate_toml(FILE, &text, Level::Final);
    assert!(problems.len() > 9, "{problems:#?}");
    for output in [
        render_human(&problems),
        render_json(&problems),
        render_for_model(&problems),
    ] {
        assert!(!output.contains(marker), "{output}");
    }
    let broken = format!("a = \"{marker}\" oops");
    assert!(!render_human(&validate_toml(FILE, &broken, Level::Draft)).contains(marker));
}

#[test]
fn pointers_are_escaped() {
    let text = format!("\"a/b~c\" = 1\n{MINIMAL}");
    assert_eq!(
        validate_toml(FILE, &text, Level::Draft)[0].pointer,
        "/a~1b~0c"
    );
}

// Semantic checks through the context.

struct FakeFiles(BTreeMap<&'static str, (FileStatus, &'static str)>);

impl ProjectFiles for FakeFiles {
    fn status(&self, path: &str) -> FileStatus {
        self.0.get(path).map_or(FileStatus::Missing, |file| file.0)
    }
    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>> {
        let bytes = self.0.get(path)?.1.as_bytes();
        Some(bytes[..bytes.len().min(limit)].to_vec())
    }
}

#[test]
fn files_come_from_the_context() {
    let text = format!(
        "{MINIMAL}[workspace]\nup = [\"./up.sh\"]\ndown = [\"bin/down.sh\"]\n[runs]\nenv_template = \"env\"\n"
    );
    let files = FakeFiles(BTreeMap::from([
        ("up.sh", (FileStatus::Tracked, "")),
        ("env", (FileStatus::Tracked, "# note\nAPI_KEY=x\n")),
    ]));
    let context = Context {
        files: Some(&files),
        catalog: None,
    };
    let problems = validate_toml_with(FILE, &text, Level::Final, &context);
    assert_eq!(codes(&problems), ["command_not_found", "secret_suspected"]);
    assert_eq!(
        (problems[1].file.as_str(), problems[1].line),
        ("env", Some(2))
    );
    // Without files, paths are reported as unverified rather than silently accepted.
    assert_eq!(
        codes(&validate_toml(FILE, &text, Level::Final)),
        ["command_unverified"; 2]
    );
    assert_eq!(validate_toml(FILE, &text, Level::Draft), []);
}

#[test]
fn keys_are_checked_against_the_catalog() {
    let text = format!(
        "{MINIMAL}[agents]\nknown = {{ enabled = true }}\nother = {{ enabled = true }}\n[conventions]\nother = {{ enabled = false }}\n"
    );
    let catalog = Catalog {
        agents: vec!["known".into()],
        conventions: vec!["docs".into()],
    };
    let context = Context {
        files: None,
        catalog: Some(&catalog),
    };
    let problems = validate_toml_with(FILE, &text, Level::Final, &context);
    assert_eq!(codes(&problems), ["unknown_agent", "unknown_convention"]);
    assert_eq!(problems[0].pointer, "/agents/other");
    assert_eq!(validate_toml(FILE, &text, Level::Final), []);
}

// Secrets. The samples are assembled here so that no scanner takes this file for a leak.

fn env_warnings(key: &str, value: &str) -> Vec<Problem> {
    let mut value_tree = tree(MINIMAL);
    value_tree["runs"] = json!({ "env": { key: value } });
    validate_tree(FILE, &value_tree, Level::Final, &Context::default())
}

#[test]
fn secret_patterns_warn_without_the_value() {
    let body = "Ab3dE6gH1jK4mN7pQ0sT2vW5";
    let mut samples: Vec<(&str, String)> = [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "gldt-",
        "glrt-",
        "npm_",
        "pypi-",
        "sk-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "AKIA",
        "ASIA",
        "AIza",
        "ya29.",
    ]
    .iter()
    .map(|prefix| ("VALUE", format!("--auth={prefix}{body}{body}")))
    .collect();
    for word in ["RSA ", "OPENSSH ", ""] {
        samples.push((
            "VALUE",
            format!("-----BEGIN {word}PRIVATE{}-----\nabc", " KEY"),
        ));
    }
    samples.push(("VALUE", "postgres://user:hunter2@db.example/app".into()));
    samples.push(("VALUE", "0123456789abcdef".repeat(2)));
    samples.push(("VALUE", format!("{body}/{body}+x=")));
    for key in [
        "MY_SECRET",
        "TOKEN",
        "DB_PASSWORD",
        "PASSWD",
        "API_KEY_ID",
        "PRIVATE_KEY",
        "CREDENTIALS",
    ] {
        samples.push((key, "changeme".into()));
        samples.push((key, "abc".into()));
    }
    for (key, value) in &samples {
        let problems = env_warnings(key, value);
        assert_eq!(codes(&problems), ["secret_suspected"], "{key} {value}");
        assert_eq!(problems[0].severity, Severity::Warning);
        assert_eq!(problems[0].pointer, format!("/runs/env/{key}"));
        let output = render_human(&problems);
        assert!(!output.contains(value.as_str()), "{output}");
        assert!(output.contains(&format!("{} characters", value.chars().count())));
        if value.len() >= 12 {
            let fifth: String = value.chars().take(5).collect();
            assert!(!problems[0].message.contains(&fifth), "{output}");
        }
    }
}

#[test]
fn ordinary_values_do_not_warn() {
    for (key, value) in [
        ("NODE_ENV", "test"),
        ("TZ", "UTC"),
        ("EMPTY", ""),
        (
            "URL",
            "https://demo-site.example/api/v2/customers/orders?page=12&sort=date",
        ),
        ("DATABASE", "postgres://db.example:5432/demo_site_test"),
        (
            "CONFIG",
            "config/environments/test/settings-2026.production.yaml",
        ),
        (
            "CLASS",
            "com.example.shop.orders.OrderServiceIntegrationTest",
        ),
        ("DASHES", "--------------------------------------------"),
        (
            "TEXT",
            "a sentence with spaces, 32 characters or more, is not a key",
        ),
        ("NAME", "disk-and-task-runner"),
    ] {
        assert_eq!(env_warnings(key, value), [], "{key}={value}");
    }
}

#[test]
fn secrets_are_searched_everywhere_but_only_at_the_final_level() {
    let token = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0");
    let text =
        format!("{MINIMAL}[tests.unit]\ntool = \"make\"\ncommand = [\"make\", \"{token}\"]\n");
    let problems = validate_toml(FILE, &text, Level::Final);
    let found: Vec<_> = problems
        .iter()
        .filter(|p| p.code == "secret_suspected")
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].pointer, "/tests/unit/command/1");
    assert_eq!(
        found[0].message,
        "looks like a secret (value \"ghp_…\", 24 characters)"
    );
    assert_eq!(validate_toml(FILE, &text, Level::Draft), []);
}

#[test]
fn env_files_are_read_line_by_line() {
    let text = "# comment\r\nNODE_ENV=test\r\n\r\nexport DB_PASSWORD='x'\r\n# OLD_URL=https://a:b@c.example\r\n# TOKEN=placeholder\r\nplain text\r\n";
    let lines: Vec<u32> = secrets::check_env_file(text)
        .iter()
        .map(|(line, _)| *line)
        .collect();
    assert_eq!(lines, [4, 5]);
}

// Git index.

#[test]
fn a_damaged_index_is_refused_without_panic() {
    // One entry, version 2: 62 bytes and a name, padded to a multiple of 8.
    let mut index = b"DIRC\0\0\0\x02\0\0\0\x01".to_vec();
    index.extend([0; 24]);
    index.extend(0o100_644u32.to_be_bytes());
    index.extend([0; 12]);
    index.extend([7; 20]);
    index.extend([0, 5]);
    index.extend(b"a/b.c\0\0\0\0\0");
    index.truncate(12 + 72);
    let end = index.len();
    index.extend([9; 20]);
    let paths = parse_index(&index, 20).expect("a valid index");
    assert!(paths.contains(b"a/b.c".as_slice()));

    assert!(parse_index(&index, 32).is_none());
    for length in 0..index.len() {
        assert!(parse_index(&index[..length], 20).is_none(), "{length}");
    }
    for at in 0..index.len() {
        for byte in [0, 4, 0x7f, 0xff] {
            let mut damaged = index.clone();
            damaged[at] = byte;
            for hash in [20, 32] {
                let _ = parse_index(&damaged, hash);
            }
        }
    }
    // A split index lists only part of the files.
    let mut split = index[..end].to_vec();
    split.extend(b"link\0\0\0\x02ab");
    split.extend([9; 20]);
    assert!(parse_index(&split, 20).is_none());
}

// Migrations. Version 1 is the first released schema, so the framework is tested with a step from
// an imaginary version 0.

fn from_zero(mut tree: Value) -> Value {
    let Some(map) = tree.as_object_mut() else {
        return tree;
    };
    let title = map.remove("title");
    let note = map.remove("owner_note");
    // Never invent: the languages were not known in version 0.
    let unknown = !map.contains_key("languages");
    if unknown {
        map.insert("languages".into(), TO_BE_DECIDED.into());
    }
    if let (Some(title), Some(project)) =
        (title, map.get_mut("project").and_then(Value::as_object_mut))
    {
        project.insert("name".into(), title);
    }
    if unknown {
        add_open_question(
            &mut tree,
            Some("/languages"),
            "Which programming languages does the repository use?",
        );
    }
    // Never lose: a value without equivalent becomes a question.
    if let Some(note) = note {
        let question =
            format!("The field owner_note no longer exists. Where should its value go: {note}?");
        add_open_question(&mut tree, None, &question);
    }
    tree
}

const FROM_ZERO: &[Migration] = &[Migration {
    from: 0,
    apply: from_zero,
}];

#[test]
fn migration_fixture_pair() {
    let read = |text| serde_json::from_str::<Value>(text).unwrap();
    let before = read(include_str!(
        "../../tests/fixtures/definition/migrations/0-to-1/before.json"
    ));
    let after = read(include_str!(
        "../../tests/fixtures/definition/migrations/0-to-1/after.json"
    ));
    let (migrated, changed) = migrate(FILE, before, FROM_ZERO, 1).unwrap();
    assert!(changed);
    assert_eq!(migrated, after);
    // The result is a valid draft, and the next check asks the human.
    let context = Context::default();
    assert_eq!(validate_tree(FILE, &migrated, Level::Draft, &context), []);
    let problems = validate_tree(FILE, &migrated, Level::Final, &context);
    let mut found = codes(&problems);
    found.sort_unstable();
    assert_eq!(found, ["definition_undecided", "open_questions_pending"]);
    // Idempotent.
    assert_eq!(
        migrate(FILE, migrated.clone(), FROM_ZERO, 1).unwrap(),
        (migrated, false)
    );
}

#[test]
fn migrations_run_in_sequence() {
    fn mark(mut tree: Value) -> Value {
        let seen = tree["schema_version"].clone();
        tree["seen"].as_array_mut().unwrap().push(seen);
        tree
    }
    let steps: Vec<Migration> = [2, 0, 1].map(|from| Migration { from, apply: mark }).into();
    let start = json!({ "schema_version": 0, "seen": [] });
    let (tree, _) = migrate(FILE, start, &steps, 3).unwrap();
    assert_eq!(tree, json!({ "schema_version": 3, "seen": [0, 1, 2] }));
}

#[test]
fn upgrade_at_the_current_version_changes_nothing() {
    let upgraded = upgrade_tree(FILE, tree(FULL)).unwrap();
    assert!(!upgraded.changed);
    assert_eq!(upgraded.tree, tree(FULL));
    assert_eq!(upgraded.problems, []);
}

#[test]
fn upgrade_refuses_what_it_cannot_migrate() {
    for (value, code) in [
        (json!({}), "schema_version_missing"),
        (json!([]), "schema_version_missing"),
        (json!({ "schema_version": "1" }), "schema_violation"),
        (json!({ "schema_version": -1 }), "schema_violation"),
        (json!({ "schema_version": 0 }), "definition_outdated"),
        (json!({ "schema_version": 2 }), "definition_too_new"),
    ] {
        assert_eq!(codes(&upgrade_tree(FILE, value).unwrap_err()), [code]);
    }
}

#[test]
fn secrets_are_found_in_free_text() {
    let token = format!("ghp_{}", "a1B2".repeat(9));
    for line in [
        format!("Use the token {token}."),
        format!("(`{token}`)"),
        "clone https://user:hunter2@example.com/x".to_string(),
        "set API_TOKEN=hunter2 first".to_string(),
        "export DB_PASSWORD='hunter2'".to_string(),
        "-----BEGIN OPENSSH PRIVATE KEY-----".to_string(),
    ] {
        let text = format!("An idea.\n\n{line}\nEnd.\n");
        assert_eq!(suspicious_lines(&text), [3], "{line}");
    }
    let prose = "A site for a bakery: the token is created by the user, the password is hashed.\n\
        See https://example.com/a/b?c=d and mail team@example.com.\nNODE_ENV=test API_TOKEN=\n\
        - `internationalisation-of-the-user-interface-in-three-languages`\n";
    assert_eq!(suspicious_lines(prose), [0u32; 0]);
}

#[test]
fn surfaces_are_a_closed_list_or_still_to_be_decided() {
    let with = |surfaces: &str| {
        format!(
            "schema_version = 1\nlanguages = [\"C\"]\n\n[project]\nname = \"demo\"\n\
             surfaces = {surfaces}\n"
        )
    };
    for good in [
        r#"["ui"]"#,
        r#"["ui", "service", "library", "cli"]"#,
        r#""to-be-decided""#,
    ] {
        assert_eq!(validate_toml(FILE, &with(good), Level::Draft), [], "{good}");
    }
    for bad in [r#"[]"#, r#"["web"]"#, r#"["ui", "ui"]"#, r#""ui""#] {
        assert!(
            !validate_toml(FILE, &with(bad), Level::Draft).is_empty(),
            "{bad}"
        );
    }
}

// The image of the end-to-end test run.

fn with_image(image: &str) -> String {
    format!("{MINIMAL}[runs]\nimage = \"{image}\"\n")
}

#[test]
fn the_test_image_is_pinned_by_digest() {
    let digest = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    for image in [
        format!("docker.io/library/node@sha256:{digest}"),
        format!("docker.io/library/node:22@sha256:{digest}"),
    ] {
        // No warning either: the digest is not taken for a secret.
        assert_eq!(validate_toml(FILE, &with_image(&image), Level::Final), []);
    }
    for image in [
        "docker.io/library/node:22",
        "docker.io/library/node",
        "node@sha256:abc",
    ] {
        let problems = validate_toml(FILE, &with_image(image), Level::Draft);
        assert_eq!(codes(&problems), ["schema_violation"], "{image}");
        assert_eq!(problems[0].pointer, "/runs/image");
        assert_eq!(
            problems[0].message,
            "must be pinned by digest, as `registry/path[:tag]@sha256:digest`; a tag alone is \
             refused (rule: pattern)"
        );
        assert!(
            problems[0]
                .hint
                .contains("e.g. \"docker.io/library/node:22@sha256:"),
            "{problems:?}"
        );
        assert!(
            problems[0].hint.contains("pinned by digest"),
            "{problems:?}"
        );
    }
    let undecided = with_image("to-be-decided");
    assert_eq!(validate_toml(FILE, &undecided, Level::Draft), []);
    assert_eq!(
        codes(&validate_toml(FILE, &undecided, Level::Final)),
        ["definition_undecided"]
    );
}

#[test]
fn end_to_end_tests_without_an_image_are_a_warning() {
    let text = format!("{MINIMAL}[tests.e2e]\ntool = \"make\"\ncommand = [\"make\", \"e2e\"]\n");
    let problems = validate_toml(FILE, &text, Level::Final);
    assert_eq!(
        codes(&problems),
        ["e2e_image_missing", "command_unverified"]
    );
    assert_eq!(problems[0].severity, Severity::Warning);
    assert_eq!(problems[0].pointer, "/runs/image");
}
