use serde_json::{json, Value};

use super::prompt::generate;
use super::toml::to_toml;
use super::*;
use crate::definition::{schema::schema, validate_toml, Level, Problem, MAX_BYTES, MAX_DEPTH};

const FULL: &str = include_str!("../../tests/fixtures/definition/valid/full.toml");

fn read(answer: &str) -> Result<String, Vec<Problem>> {
    read_answer("answer", answer.as_bytes())
}

fn parse(toml: &str) -> Value {
    ::toml::from_str(toml).expect("valid TOML")
}

/// The codes of a refused answer.
fn codes(answer: &str) -> Vec<String> {
    let problems = read(answer).expect_err("refused");
    problems.into_iter().map(|p| p.code).collect()
}

fn minimal() -> Value {
    json!({"schema_version": 1, "project": {"name": "demo-lib"}, "languages": ["C"]})
}

// The prompt.

#[test]
fn a_fixed_schema_gives_the_expected_prompt() {
    let schema = serde_json::from_str(include_str!("../../tests/fixtures/brief/schema.json"));
    let expected = include_str!("../../tests/fixtures/brief/prompt.md");
    assert_eq!(generate(&schema.unwrap()), expected);
}

/// Visit every subschema, with its keywords.
fn subschemas<'v>(node: &'v Value, visit: &mut dyn FnMut(&'v Value)) {
    visit(node);
    for key in ["properties", "$defs"] {
        for child in node[key].as_object().into_iter().flat_map(|m| m.values()) {
            subschemas(child, visit);
        }
    }
    for key in ["anyOf", "prefixItems"] {
        for child in node[key].as_array().into_iter().flatten() {
            subschemas(child, visit);
        }
    }
    for key in ["items", "additionalProperties", "propertyNames", "not"] {
        if node[key].is_object() {
            subschemas(&node[key], visit);
        }
    }
}

#[test]
fn the_prompt_says_everything_the_schema_says() {
    let prompt = prompt();
    subschemas(schema(), &mut |node| {
        let mut texts: Vec<String> = Vec::new();
        texts.extend(node["description"].as_str().map(String::from));
        if !std::ptr::eq(node, schema()) {
            texts.extend(node["title"].as_str().map(String::from));
        }
        for key in ["examples", "enum"] {
            let values = node[key].as_array().into_iter().flatten();
            texts.extend(values.map(|value| format!("`{value}`")));
        }
        texts.extend(node["pattern"].as_str().map(|p| format!("`{p}`")));
        for text in texts {
            assert!(prompt.contains(&text), "missing: {text}");
        }
    });
    for rule in schema()["allOf"].as_array().unwrap() {
        let text = rule["description"].as_str().expect("a rule says itself");
        assert!(prompt.contains(text), "missing: {text}");
    }
}

/// A new keyword must be taught to the generator (and added here), or the model would not know
/// a rule its answer is judged by.
#[test]
fn every_keyword_of_the_schema_is_known_to_the_generator() {
    let anywhere = "$ref additionalProperties anyOf const default description enum examples items \
         maxItems maxLength maxProperties maximum minItems minLength minimum pattern prefixItems \
         properties required title type uniqueItems propertyNames not";
    let at_the_root = "$schema $id allOf $defs";
    subschemas(schema(), &mut |node| {
        for key in node.as_object().unwrap().keys() {
            let known = anywhere.split_whitespace().any(|k| k == key)
                || (std::ptr::eq(node, schema()) && at_the_root.split(' ').any(|k| k == key));
            assert!(known, "unknown keyword {key}");
        }
    });
}

#[test]
fn the_smallest_answer_of_the_prompt_is_valid() {
    let prompt = prompt();
    let (_, fence) = prompt.rsplit_once("## Smallest valid answer").unwrap();
    read(fence).expect("valid");
}

// The correction.

#[test]
fn an_invalid_answer_gives_the_expected_correction() {
    let answer = include_str!("../../tests/fixtures/brief/invalid-answer.json");
    let expected = include_str!("../../tests/fixtures/brief/correction.txt");
    assert_eq!(correction(&read(answer).unwrap_err()), expected);
}

#[test]
fn a_wrong_version_never_talks_about_upgrading() {
    for version in [json!(0), json!(2), json!(null), json!("1"), json!(1.5)] {
        let mut answer = minimal();
        answer["schema_version"] = version;
        let problems = read(&answer.to_string()).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].code, "schema_violation");
        assert_eq!(problems[0].pointer, "/schema_version");
        assert!(!correction(&problems).contains("run `"), "{problems:?}");
    }
    let mut answer = minimal();
    answer.as_object_mut().unwrap().remove("schema_version");
    let problems = read(&answer.to_string()).unwrap_err();
    assert_eq!(problems[0].code, "schema_version_missing");
    assert_eq!(problems[0].hint, "write \"schema_version\": 1");
}

// Reading.

#[test]
fn what_models_put_around_the_json_is_tolerated() {
    let json = minimal().to_string();
    let expected = read(&json).unwrap();
    for answer in [
        format!("\u{feff}{json}"),
        format!("\n\n  {json}\n"),
        format!("```\n{json}\n```"),
        format!("\n```json\r\n{json}\r\n```\r\n"),
    ] {
        assert_eq!(read(&answer).as_ref(), Ok(&expected), "{answer}");
    }
}

#[test]
fn anything_else_around_the_json_is_refused() {
    let json = minimal().to_string();
    for answer in [
        String::new(),
        "```".into(),
        "``````".into(),
        format!("Here it is: {json}"),
        format!("{json}\nDone."),
        format!("{json}{json}"),
        format!("```json\n{json}\n```\n```json\n{json}\n```"),
        json.replace("[\"C\"]", "[\"C\",]"),
        json.replace("[\"C\"]", "NaN"),
    ] {
        assert_eq!(codes(&answer), ["definition_parse_error"], "{answer}");
    }
    let bytes = read_answer("answer", b"{\"a\": \"\xff\"}").unwrap_err();
    assert_eq!(bytes[0].code, "definition_parse_error");
}

#[test]
fn a_syntax_error_gives_its_line_in_the_whole_answer() {
    let problems = read("\n```json\n{\n  oops\n}\n```").unwrap_err();
    assert_eq!(problems[0].line, Some(4));
    assert!(problems[0].message.contains("at line 4, column 3"));
}

#[test]
fn a_duplicate_key_is_refused_without_its_values() {
    let answer = r#"{"schema_version": 1, "project": {"name": "a", "name": "s3cr3t"}}"#;
    let problems = read(answer).unwrap_err();
    assert_eq!(problems[0].code, "definition_parse_error");
    assert!(problems[0]
        .message
        .contains("the key \"name\" appears twice"));
    assert!(!correction(&problems).contains("s3cr3t"));
}

#[test]
fn an_integral_number_is_an_integer() {
    let answer = r#"{"schema_version": 1.0, "project": {"name": "a"}, "languages": ["C"],
        "workspace": {"timeout_seconds": 3e2}}"#;
    assert!(read(answer).unwrap().contains("timeout_seconds = 300\n"));
    assert_eq!(codes(&answer.replace("3e2", "300.5")), ["schema_violation"]);
}

#[test]
fn size_and_depth_are_bounded() {
    let json = minimal().to_string();
    let padded = |size: usize| json.clone() + &" ".repeat(size - json.len());
    assert!(read(&padded(MAX_BYTES)).is_ok());
    assert_eq!(codes(&padded(MAX_BYTES + 1)), ["definition_too_large"]);

    let nested = |n: usize| "[".repeat(n) + &"]".repeat(n);
    assert_eq!(codes(&nested(MAX_DEPTH)), ["schema_violation"]);
    assert_eq!(codes(&nested(MAX_DEPTH + 1)), ["definition_too_deep"]);
    assert_eq!(codes(&"[".repeat(MAX_BYTES)), ["definition_too_deep"]);
    // Brackets in a string are not nesting.
    let mut answer = minimal();
    answer["project"]["description"] = format!("\\\" {}", "[{".repeat(100)).into();
    assert!(read(&answer.to_string()).is_ok());
}

#[test]
fn a_toml_form_over_the_limit_is_refused() {
    // One escaped character is 6 bytes in JSON and 10 in TOML.
    let argument = "\\u0001".repeat(1500);
    let answer = format!(
        r#"{{"schema_version": 1, "project": {{"name": "a"}}, "languages": ["C"],
            "workspace": {{"up": ["x", "{argument}", "{argument}", "{argument}", "{argument}", "{argument}"]}}}}"#
    );
    assert!(answer.len() < MAX_BYTES);
    assert_eq!(codes(&answer), ["definition_too_large"]);
}

// Writing.

/// Written, read back and compared.
fn round_trip(tree: &Value) -> String {
    let toml = to_toml(tree);
    assert_eq!(&parse(&toml), tree, "{toml}");
    assert_eq!(validate_toml("t", &toml, Level::Draft), [], "{toml}");
    toml
}

#[test]
fn json_to_toml_and_back() {
    round_trip(&minimal());
    let full = parse(FULL);
    let toml = round_trip(&full);
    assert_eq!(read(&full.to_string()).unwrap(), toml);

    let mut tree = minimal();
    tree["agents"] = json!({});
    tree["container"] = json!({"requires": []});
    tree["open_questions"] = json!([]);
    round_trip(&tree);
}

#[test]
fn hostile_strings_stay_strings() {
    let mut tree = minimal();
    let hostile = [
        "\"\n[agents.x]\nenabled = true\n",
        "''' \"\"\" \\ \\u0041 # $(touch marker) `id` ${HOME}",
        "\u{1b}[31m\u{7f}\u{85}\r\t\u{0001}",
        "\u{202e}\u{200b}\u{feff}\u{2028}",
        "été 日本 🚀",
        "",
    ];
    let mut up = vec!["x"];
    up.extend(hostile);
    tree["workspace"] = json!({ "up": up });
    let toml = round_trip(&tree);
    assert_eq!(toml.lines().filter(|l| l.starts_with('[')).count(), 2);
    let shown = |c: char| c == '\n' || !(c.is_control() || spillway_common::text::is_hidden(c));
    assert!(toml.chars().all(shown), "{toml}");
}

#[test]
fn the_order_of_the_answer_does_not_matter() {
    let one = r#"{"schema_version": 1, "project": {"name": "a", "group": "g"}, "languages": ["C"],
        "agents": {"qa-back": {"enabled": true}, "fixer": {"enabled": false}}}"#;
    let other = r#"{"agents": {"fixer": {"enabled": false}, "qa-back": {"enabled": true}},
        "languages": ["C"], "project": {"group": "g", "name": "a"}, "schema_version": 1}"#;
    let expected = "schema_version = 1\nlanguages = [\"C\"]\n\n[project]\nname = \"a\"\n\
        group = \"g\"\n\n[agents.fixer]\nenabled = false\n\n[agents.qa-back]\nenabled = true\n";
    assert_eq!(read(one).unwrap(), expected);
    assert_eq!(read(other).unwrap(), expected);
}

/// The model has none of Spillway's repository: the prompt must stand on its own.
#[test]
fn the_prompt_refers_to_no_file_of_the_repository() {
    let prompt = prompt();
    assert!(!prompt.contains("specs/") && !prompt.contains("DRAFT"));
}

#[test]
fn the_prompt_names_the_surfaces_a_model_may_write() {
    let prompt = prompt();
    let at = prompt.find("surfaces").expect("the field is described");
    for value in ["ui", "service", "library", "cli"] {
        assert!(prompt[at..].contains(&format!("\"{value}\"")), "{value}");
    }
}

#[test]
fn a_key_the_catalogue_does_not_have_is_refused() {
    for (table, entry, code) in [
        (
            "agents",
            json!({"back-dev": {"enabled": true}}),
            "unknown_agent",
        ),
        (
            "agents",
            json!({"roles": {"back-dev": {"image": "to-be-decided"}}}),
            "unknown_agent",
        ),
        (
            "conventions",
            json!({"tdd": {"enabled": false}}),
            "unknown_convention",
        ),
    ] {
        let mut answer = minimal();
        answer[table] = entry;
        assert_eq!(codes(&answer.to_string()), [code], "{answer}");
    }
    let mut answer = minimal();
    answer["agents"] = json!({"dev-back": {"enabled": true}});
    assert!(read(&answer.to_string()).is_ok());
}

#[test]
fn the_prompt_lists_the_keys_of_the_catalogue() {
    let prompt = prompt();
    let catalog = crate::catalog::keys();
    for (at, keys) in [
        ("`/agents`", &catalog.agents),
        ("`/conventions`", &catalog.conventions),
    ] {
        let line = prompt
            .lines()
            .find(|l| l.starts_with(&format!("- {at}")))
            .expect(at);
        for key in keys {
            assert!(line.contains(&format!("`{key}`")), "{key}: {line}");
        }
    }
}
