//! Heuristics for values that look like secrets. A safety net, not a guarantee. A message gives
//! the first characters and the length of a value, never the value.

use serde_json::Value;
use spillway_common::secrets::{entropy, has_credential_shape, is_private_key};

use super::semantic::each_child;
use super::Report;

pub(super) const HINT: &str = "remove it; secrets are supplied by the runner, never committed";

const KEY_WORDS: [&str; 7] = [
    "SECRET",
    "TOKEN",
    "PASSWORD",
    "PASSWD",
    "API_KEY",
    "PRIVATE_KEY",
    "CREDENTIAL",
];

pub(super) fn check_tree(tree: &Value, report: &mut Report<'_>) {
    walk(tree, &mut Vec::new(), report);
}

fn walk(value: &Value, path: &mut Vec<String>, report: &mut Report<'_>) {
    let Value::String(text) = value else {
        return each_child(value, path, |child, path| walk(child, path, report));
    };
    let key = match path.as_slice() {
        [runs, env, key] if runs == "runs" && env == "env" => Some(key.as_str()),
        [workspace, file, _, key] if workspace == "workspace" && file == "env_file" => {
            Some(key.as_str())
        }
        _ => None,
    };
    // The digest that pins an image is long and random, and public.
    let searched = if is_image(path) {
        without_digest(text)
    } else {
        text
    };
    if let Some(message) = suspicion(key, searched) {
        report.warning(path, "secret_suspected", &message, HINT);
    }
}

/// The fields that hold an image reference.
fn is_image(path: &[String]) -> bool {
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    matches!(
        path.as_slice(),
        ["runs" | "agents", "image"]
            | ["agents", "roles", _, "image"]
            | ["workspace", "containers", _, "image"]
    )
}

/// An image reference without its `@sha256:<digest>`, if it ends with one.
fn without_digest(reference: &str) -> &str {
    match reference.split_once("@sha256:") {
        Some((name, digest))
            if digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            name
        }
        _ => reference,
    }
}

/// Suspicious lines of a `.env` file, with their line numbers.
pub(super) fn check_env_file(text: &str) -> Vec<(u32, String)> {
    let mut found = Vec::new();
    for (line, content) in (1..).zip(text.lines()) {
        let content = content.trim();
        // Comments are searched too: a commented-out secret is still committed.
        let assignment = content.trim_start_matches('#').trim_start();
        let assignment = assignment.strip_prefix("export ").unwrap_or(assignment);
        let (key, value) = match assignment.split_once('=') {
            Some((key, value)) if !content.starts_with('#') => (Some(key.trim()), value),
            Some((_, value)) => (None, value),
            None => (None, assignment),
        };
        let value = value.trim().trim_matches(['"', '\'']);
        if let Some(message) = suspicion(key, value) {
            found.push((line, message));
        }
    }
    found
}

/// Numbers of the lines of a free text that seem to hold a secret. Nothing of the values.
pub fn suspicious_lines(text: &str) -> Vec<u32> {
    let suspect = |word: &str| {
        // Punctuation and Markdown around a word.
        let word = word.trim_matches(|c: char| c.is_ascii_punctuation() && !"-_/+=".contains(c));
        let assigned = word.split_once('=').is_some_and(|(key, value)| {
            let value = value.trim_matches(['"', '\'', '`']);
            !value.is_empty() && suspicion(Some(key), value).is_some()
        });
        assigned || suspicion(None, word).is_some()
    };
    (1..)
        .zip(text.lines())
        .filter(|(_, line)| is_private_key(line) || line.split_whitespace().any(suspect))
        .map(|(number, _)| number)
        .collect()
}

fn suspicion(key: Option<&str>, value: &str) -> Option<String> {
    let named = key.is_some_and(|key| {
        let key = key.to_ascii_uppercase();
        KEY_WORDS.iter().any(|word| key.contains(word))
    });
    let reason = if has_credential_shape(value) || is_random(value) {
        "looks like a secret"
    } else if named {
        "the variable name announces a secret"
    } else {
        return None;
    };
    let length = value.chars().count();
    // Four characters of a short value would give too much of it away.
    Some(if length >= 12 {
        let start: String = value.chars().take(4).collect();
        format!("{reason} (value \"{start}…\", {length} characters)")
    } else {
        format!("{reason} (value hidden, {length} characters)")
    })
}

/// 32 characters or more, no space, high entropy.
fn is_random(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) {
        return false;
    }
    // Paths and URLs are long and varied without being random: look at their parts, and at the
    // whole only when it mixes cases and digits like an encoded key.
    let part = |part: &str| {
        let hex = part.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        part.chars().any(|c| c.is_ascii_digit())
            && part.chars().any(|c| c.is_ascii_alphabetic())
            && entropy(part) >= if hex { 3.0 } else { 4.0 }
    };
    let long = |text: &str| text.chars().count() >= 32;
    let mixed = |text: &str| {
        text.chars().any(|c| c.is_ascii_uppercase())
            && text.chars().any(|c| c.is_ascii_lowercase())
            && text.chars().any(|c| c.is_ascii_digit())
    };
    value
        .split(['/', '.', ':', '=', ',', '@', '?', '&', '#'])
        .any(|text| long(text) && part(text))
        || (!value.contains("://") && long(value) && mixed(value) && entropy(value) >= 4.2)
}
