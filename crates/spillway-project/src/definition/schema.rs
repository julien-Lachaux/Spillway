//! JSON Schema validation, and its errors in words a person or a model can act on.

use std::sync::OnceLock;

use jsonschema::error::{TypeKind, ValidationError, ValidationErrorKind as Kind};
use jsonschema::{PatternOptions, Validator};
use serde_json::{Map, Value};

use super::{shorten, Report, Severity, MAX_LISTED};

/// The one copy of the schema, embedded so that validation needs no file besides the definition.
const SCHEMA: &str = include_str!("../../../../specs/project-definition.schema.json");

pub(crate) fn schema() -> &'static Value {
    static PARSED: OnceLock<Value> = OnceLock::new();
    PARSED.get_or_init(|| serde_json::from_str(SCHEMA).expect("the embedded schema is JSON"))
}

/// Compile a schema with the linear-time regex engine: patterns run on untrusted text.
pub(super) fn compile(schema: &Value) -> Validator {
    jsonschema::draft202012::options()
        .with_pattern_options(PatternOptions::regex())
        .build(schema)
        .expect("the embedded schema compiles")
}

fn validator() -> &'static Validator {
    static COMPILED: OnceLock<Validator> = OnceLock::new();
    COMPILED.get_or_init(|| compile(schema()))
}

pub(super) fn check(tree: &Value, report: &mut Report<'_>) {
    for error in validator().iter_errors(tree) {
        if report.errors < MAX_LISTED {
            explain(&error, report);
        } else {
            report.count(Severity::Error); // Not listed: do not pay for its message.
        }
    }
}

fn explain(error: &ValidationError<'_>, report: &mut Report<'_>) {
    let mut path = split_pointer(error.instance_path().as_str());
    let mut violation = |path: &[String], message: String, hint: String| {
        report.error(path, "schema_violation", &message, &hint);
    };
    let message = match error.kind() {
        Kind::AnyOf { context } => {
            // Report the errors of the alternative the author was writing: the one whose type fits.
            let fits = |branch: &&Vec<ValidationError<'static>>| {
                !branch.iter().any(|e| {
                    e.instance_path() == error.instance_path()
                        && matches!(e.kind(), Kind::Type { .. } | Kind::Constant { .. })
                })
            };
            if let Some(branch) = context.iter().find(fits) {
                for error in branch {
                    explain(error, report);
                }
                return;
            }
            let expected = schema()
                .pointer(error.schema_path().as_str())
                .and_then(Value::as_array)
                .map(|branches| branches.iter().map(shape).collect::<Vec<_>>().join(" or "))
                .unwrap_or_default();
            format!(
                "must be {expected}, found {} (rule: anyOf)",
                found(error.instance())
            )
        }
        Kind::AdditionalProperties { unexpected } => {
            let known = known_fields(&path);
            for name in unexpected {
                path.push(name.clone());
                let hint = if known.is_empty() {
                    "remove it".to_string()
                } else {
                    format!("remove it; the fields accepted here are {known}")
                };
                violation(
                    &path,
                    format!(
                        "unknown field \"{}\" (rule: additionalProperties)",
                        shorten(name)
                    ),
                    hint,
                );
                path.pop();
            }
            return;
        }
        Kind::PropertyNames { error: inner } => {
            let hint = format!("rename it; {}", hint(&path));
            path.push(inner.instance().as_str().unwrap_or_default().to_string());
            let rule = match inner.kind() {
                Kind::Not { schema } => format!(
                    "must not match {} (rule: propertyNames not)",
                    schema["pattern"].as_str().unwrap_or("the reserved names")
                ),
                Kind::Pattern { pattern } => {
                    format!("must match {pattern} (rule: propertyNames pattern)")
                }
                other => format!("is not accepted (rule: propertyNames {})", other.keyword()),
            };
            violation(&path, format!("this name {rule}"), hint);
            return;
        }
        Kind::Required { property } => {
            let name = property.as_str().unwrap_or_default();
            if path.is_empty() && name == "schema_version" {
                return; // Already reported with its own code.
            }
            let (message, hint) = missing(name, &path, error.schema_path().as_str());
            violation(&path, message, hint);
            return;
        }
        Kind::Type { kind } => {
            let expected = match kind {
                TypeKind::Single(one) => type_name(one.as_str()).to_string(),
                TypeKind::Multiple(many) => many
                    .iter()
                    .map(|one| type_name(one.as_str()))
                    .collect::<Vec<_>>()
                    .join(" or "),
            };
            format!(
                "must be {expected}, found {} (rule: type)",
                found(error.instance())
            )
        }
        Kind::Constant { expected_value } => format!("must be {expected_value} (rule: const)"),
        Kind::Enum { options } => format!("must be one of {options} (rule: enum)"),
        Kind::MinLength { limit: 1 } | Kind::MinItems { limit: 1 } => {
            format!("must not be empty (rule: {} 1)", error.kind().keyword())
        }
        Kind::MinLength { limit } => {
            format!("must have at least {limit} characters (rule: minLength {limit})")
        }
        Kind::MaxLength { limit } => {
            format!("must have at most {limit} characters (rule: maxLength {limit})")
        }
        Kind::MinItems { limit } => {
            format!("must have at least {limit} items (rule: minItems {limit})")
        }
        Kind::MaxItems { limit } => {
            format!("must have at most {limit} items (rule: maxItems {limit})")
        }
        Kind::MaxProperties { limit } => {
            format!("must have at most {limit} entries (rule: maxProperties {limit})")
        }
        Kind::Minimum { limit } => format!("must be at least {limit} (rule: minimum {limit})"),
        Kind::Maximum { limit } => format!("must be at most {limit} (rule: maximum {limit})"),
        Kind::Pattern { pattern } => format!("must match {pattern} (rule: pattern)"),
        Kind::UniqueItems => "must not contain the same item twice (rule: uniqueItems)".into(),
        // Never the library's own message: it quotes the rejected value.
        other => format!("does not follow the schema (rule: {})", other.keyword()),
    };
    let hint = if error.instance().is_null() {
        "leave an optional field out instead of setting it to null".to_string()
    } else {
        hint(&path)
    };
    violation(&path, message, hint);
}

/// Message and hint for a missing field, with the convention that requires it if there is one.
fn missing(name: &str, path: &[String], schema_path: &str) -> (String, String) {
    let rule = schema_path
        .strip_prefix("/allOf/")
        .and_then(|rest| rest.split_once("/then"))
        .and_then(|(index, _)| schema().pointer(&format!("/allOf/{index}")));
    let convention = rule
        .and_then(|rule| rule.pointer("/if/properties/conventions/required/0"))
        .and_then(Value::as_str);
    let mut field = path.to_vec();
    field.push(name.to_string());
    let (Some(rule), Some(convention)) = (rule, convention) else {
        return (
            format!("missing required field \"{name}\" (rule: required)"),
            format!("add it: {}", hint(&field)),
        );
    };
    // When the whole table is missing, say which of its fields the rule wants.
    if path.is_empty() {
        if let Some(inner) = rule
            .pointer(&format!("/then/properties/{name}/required/0"))
            .and_then(Value::as_str)
        {
            field.push(inner.to_string());
        }
    }
    (
        format!("missing required field \"{name}\", because conventions/{convention} is enabled"),
        format!("declare {}, or disable the convention", field.join(".")),
    )
}

/// What the schema says about a field: its nearest description and example.
fn hint(path: &[String]) -> String {
    let field = Field::find(path);
    let example = field
        .example
        .map(|example| format!("e.g. {example}"))
        .unwrap_or_default();
    let text = match (field.argv, path.last().map(String::as_str)) {
        (true, Some("0")) => "the first item is the program to run, without spaces".to_string(),
        (true, Some(last)) if last.parse::<usize>().is_ok() => {
            "one item per argument, as plain text; no shell runs the command".to_string()
        }
        _ => first_sentence(field.description).to_string(),
    };
    match (text.is_empty(), example.is_empty()) {
        (false, false) => format!("{text}; {example}"),
        (false, true) => text,
        (true, false) => example,
        (true, true) => "see the project definition schema".into(),
    }
}

fn first_sentence(text: &str) -> &str {
    let end = text
        .match_indices(". ")
        .map(|(at, _)| at)
        .find(|&at| !text[..at].ends_with("i.e") && !text[..at].ends_with("e.g"))
        .unwrap_or(text.len());
    text[..end].trim_end_matches('.')
}

struct Field {
    description: &'static str,
    example: Option<&'static Value>,
    /// The path goes through an item of a command.
    argv: bool,
}

impl Field {
    fn find(path: &[String]) -> Field {
        let mut field = Field {
            description: "",
            example: None,
            argv: false,
        };
        let mut node = schema();
        for segment in path {
            let Some((next, argv)) = step(node, segment) else {
                break;
            };
            node = next;
            field.argv = argv;
            for source in [node, resolve(node)] {
                if let Some(text) = source["description"].as_str() {
                    field.description = text;
                    // Tables look different in TOML and in JSON: only show other examples.
                    field.example = source["examples"].get(0).filter(|e| !e.is_object());
                    break;
                }
            }
        }
        field
    }
}

fn resolve(mut node: &'static Value) -> &'static Value {
    while let Some(target) = node["$ref"]
        .as_str()
        .and_then(|r| schema().pointer(r.trim_start_matches('#')))
    {
        node = target;
    }
    node
}

/// The subschema of one key or index, and whether it is an item of a command.
fn step(node: &'static Value, segment: &str) -> Option<(&'static Value, bool)> {
    let node = resolve(node);
    if let Some(field) = node["properties"].get(segment) {
        return Some((field, false));
    }
    if node["additionalProperties"].is_object() {
        return Some((&node["additionalProperties"], false));
    }
    if let Ok(index) = segment.parse::<usize>() {
        if let Some(item) = node["prefixItems"].get(index) {
            return Some((item, true));
        }
        if node["items"].is_object() {
            return Some((&node["items"], node["prefixItems"].is_array()));
        }
    }
    node["anyOf"]
        .as_array()?
        .iter()
        .find_map(|branch| step(branch, segment))
}

/// The subschema of one key or index.
pub(crate) fn child(node: &'static Value, segment: &str) -> Option<&'static Value> {
    step(node, segment).map(|(child, _)| child)
}

/// The declared fields of a table, in the order of the schema.
pub(crate) fn properties(node: &'static Value) -> Option<&'static Map<String, Value>> {
    resolve(node)["properties"].as_object()
}

/// The declared fields of the table at `path`, as a list for a hint.
fn known_fields(path: &[String]) -> String {
    let mut node = schema();
    for segment in path {
        match step(node, segment) {
            Some((next, _)) => node = next,
            None => return String::new(),
        }
    }
    properties(node)
        .map(|fields| fields.keys().cloned().collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

/// A subschema in a few words.
fn shape(node: &'static Value) -> String {
    let node = resolve(node);
    if let Some(value) = node.get("const") {
        return value.to_string();
    }
    match node["type"].as_str() {
        Some("array") if node["items"]["type"] == "string" => "a list of strings".into(),
        Some(name) => type_name(name).into(),
        None => "another shape".into(),
    }
}

fn type_name(json: &str) -> &'static str {
    match json {
        "array" => "a list",
        "boolean" => "true or false",
        "integer" => "an integer",
        "null" => "null",
        "number" => "a number",
        "object" => "a table",
        _ => "a string",
    }
}

/// The kind of a rejected value, never the value: it could be a secret.
fn found(value: &Value) -> &'static str {
    match value {
        Value::Bool(_) => "a boolean",
        Value::Number(n) if n.is_f64() => "a number",
        Value::Number(_) => "an integer",
        Value::Null => "null",
        Value::Array(_) => "a list",
        Value::Object(_) => "a table",
        Value::String(_) => "a string",
    }
}

fn split_pointer(pointer: &str) -> Vec<String> {
    pointer
        .split('/')
        .skip(1)
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect()
}
