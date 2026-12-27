//! JSON tree to TOML text, always the same bytes for the same content.

use serde_json::{Map, Value};

use spillway_common::text::is_hidden;

use crate::definition::schema;

/// Write a schema-valid definition: fields in the order of the schema, free names sorted.
pub fn to_toml(tree: &Value) -> String {
    let mut out = String::new();
    if let Some(map) = tree.as_object() {
        table(map, Some(schema::schema()), "", &mut out);
    }
    out
}

/// The content of the table named `path`, whose header is already written.
fn table(map: &Map<String, Value>, node: Option<&'static Value>, path: &str, out: &mut String) {
    let entries = ordered(map, node);
    for (name, value) in entries.iter().filter(|(_, value)| !is_table(value)) {
        out.push_str(&format!("{} = {}\n", key(name), inline(value)));
    }
    for (name, value) in entries.iter().filter(|(_, value)| is_table(value)) {
        let node = node.and_then(|node| schema::child(node, name));
        let path = match path {
            "" => key(name),
            _ => format!("{path}.{}", key(name)),
        };
        match value {
            Value::Object(map) => {
                // A table holding only tables exists through them.
                if map.is_empty() || !map.values().all(is_table) {
                    out.push_str(&format!("\n[{path}]\n"));
                }
                table(map, node, &path, out);
            }
            Value::Array(items) => {
                let node = node.and_then(|node| schema::child(node, "0"));
                for map in items.iter().filter_map(Value::as_object) {
                    out.push_str(&format!("\n[[{path}]]\n"));
                    table(map, node, &path, out);
                }
            }
            _ => {}
        }
    }
}

fn is_table(value: &Value) -> bool {
    match value {
        Value::Object(_) => true,
        Value::Array(items) => !items.is_empty() && items.iter().all(Value::is_object),
        _ => false,
    }
}

fn ordered<'v>(
    map: &'v Map<String, Value>,
    node: Option<&'static Value>,
) -> Vec<(&'v String, &'v Value)> {
    let known = node.and_then(schema::properties);
    let rank = |name: &str| {
        known
            .and_then(|fields| fields.keys().position(|field| field == name))
            .unwrap_or(usize::MAX)
    };
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by_key(|(name, _)| (rank(name), *name));
    entries
}

fn inline(value: &Value) -> String {
    match value {
        Value::String(text) => string(text),
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(inline).collect();
            format!("[{}]", items.join(", "))
        }
        // Only in a list that mixes shapes, which the schema never accepts.
        Value::Object(map) => {
            let entries: Vec<_> = ordered(map, None)
                .into_iter()
                .map(|(name, value)| format!("{} = {}", key(name), inline(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
        // Booleans and numbers are written alike in both formats.
        other => other.to_string(),
    }
}

fn key(name: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if !name.is_empty() && name.chars().all(bare) {
        name.to_string()
    } else {
        string(name)
    }
}

/// A basic string. What a reviewer could not see is escaped.
fn string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || is_hidden(c) => {
                out.push_str(&format!("\\U{:08X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
