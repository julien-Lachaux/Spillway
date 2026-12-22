//! Heuristics for values that look like secrets. A safety net, not a guarantee. A message gives
//! the first characters and the length of a value, never the value.

use std::collections::HashMap;

use serde_json::Value;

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

/// Prefixes of well-known credentials, with the least number of token characters that follow.
const PREFIXES: [(&str, usize); 19] = [
    ("ghp_", 16),
    ("gho_", 16),
    ("ghu_", 16),
    ("ghs_", 16),
    ("ghr_", 16),
    ("github_pat_", 16),
    ("glpat-", 16),
    ("gldt-", 16),
    ("glrt-", 16),
    ("npm_", 30),
    ("pypi-", 30),
    ("sk-", 30),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("xoxa-", 16),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("ya29.", 20),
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
        _ => None,
    };
    if let Some(message) = suspicion(key, text) {
        report.warning(path, "secret_suspected", &message, HINT);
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

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn has_credential_shape(value: &str) -> bool {
    is_private_key(value)
        || has_url_password(value)
        || PREFIXES.iter().any(|&(p, n)| has_token(value, p, n))
}

fn is_private_key(value: &str) -> bool {
    value
        .split_once("-----BEGIN ")
        .is_some_and(|(_, rest)| rest.contains("PRIVATE KEY-----"))
}

/// `prefix` at the start of a word, followed by at least `least` token characters.
fn has_token(value: &str, prefix: &str, least: usize) -> bool {
    value.match_indices(prefix).any(|(at, _)| {
        let starts_word = !value[..at].ends_with(|c: char| c.is_ascii_alphanumeric());
        let rest = &value[at + prefix.len()..];
        starts_word && rest.chars().take_while(|&c| is_token_char(c)).count() >= least
    })
}

/// `scheme://user:password@host`.
fn has_url_password(value: &str) -> bool {
    value.split("://").skip(1).any(|rest| {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        authority
            .rsplit_once('@')
            .and_then(|(user, _)| user.split_once(':'))
            .is_some_and(|(_, password)| !password.is_empty())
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

/// Shannon entropy, in bits per character.
fn entropy(text: &str) -> f64 {
    let mut counts: HashMap<char, u32> = HashMap::new();
    let mut total = 0u32;
    for c in text.chars() {
        *counts.entry(c).or_default() += 1;
        total += 1;
    }
    counts
        .values()
        .map(|&n| {
            let share = f64::from(n) / f64::from(total);
            -share * share.log2()
        })
        .sum()
}
