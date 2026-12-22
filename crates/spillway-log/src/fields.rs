//! Validation of every value of the journal. Values may come from a model's output: each is
//! matched against a pattern with a bounded length, and none is ever repeated in an error.
//! The same rules apply when writing and when reading the journal back.

use spillway_common::request::is_model_id;

pub const TYPES: [&str; 10] = [
    "planning",
    "code",
    "tests",
    "refactor",
    "docs",
    "commit-message",
    "debug",
    "deploy",
    "env-setup",
    "misc",
];
pub const AGENTS: [&str; 11] = [
    "project-lead",
    "lead-architect",
    "dev-back",
    "dev-front",
    "qa-back",
    "qa-front",
    "fixer",
    "review-code",
    "review-pr",
    "review-security",
    "review-release",
];
pub const LANES: [&str; 2] = ["agent", "single"];
pub const PICKED_BY: [&str; 4] = ["matrix", "escalation", "fallback-up", "operator"];
pub const OUTCOMES: [&str; 4] = ["done", "gave-up", "quota", "error"];
pub const VERDICTS: [&str; 3] = ["accepted", "changes", "rejected"];
pub const YES_NO: [&str; 2] = ["yes", "no"];

pub const MAX_LEVEL: u32 = 99;
pub const MAX_ATTEMPTS: u64 = 10_000;
pub const MAX_TOKENS: u64 = 1_000_000_000_000;
const MAX_REASON_CHARS: usize = 500;

/// The bound of any level. `start` and `approve` also check it against the matrix file when there
/// is one; reading the journal keeps this bound only, so that an old level stays readable after
/// the matrix changes.
pub fn level(level: u32) -> Result<(), String> {
    if (1..=MAX_LEVEL).contains(&level) {
        Ok(())
    } else {
        Err(format!("the level must be from 1 to {MAX_LEVEL}"))
    }
}

pub fn one_of(what: &str, value: &str, allowed: &[&str]) -> Result<(), String> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(format!("{what} must be one of: {}", allowed.join(", ")))
    }
}

/// Letters, digits and `extra`; starts with a letter or a digit.
fn is_name(value: &str, max: usize, extra: &str) -> bool {
    value.len() <= max
        && value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn check(valid: bool, message: &str) -> Result<(), String> {
    valid.then_some(()).ok_or_else(|| message.to_string())
}

pub fn task(value: &str) -> Result<(), String> {
    check(
        is_name(value, 100, "._#-"),
        "the task id must be 1 to 100 letters, digits or . _ # -, starting with a letter or a digit",
    )
}

/// A project of the matrix: `[projects.<id>]`.
pub fn project(value: &str) -> Result<(), String> {
    check(
        spillway_routing::is_project_id(value),
        "the project must be 1 to 128 letters, digits or . _ : -, starting with a letter or a digit",
    )
}

/// `owner/repo`, with the nested groups of some forges.
pub fn repo(value: &str) -> Result<(), String> {
    let segment = |s: &str| {
        !matches!(s, "" | "." | "..")
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    check(
        value.len() <= 200 && value.contains('/') && value.split('/').all(segment),
        "the repository must be owner/repo (letters, digits, . _ -, 200 characters at most)",
    )
}

pub fn model(value: &str) -> Result<(), String> {
    check(
        is_model_id(value),
        "a model id must be provider/model@version",
    )
}

/// The reviewer is a model, or the operator.
pub fn reviewer(value: &str) -> Result<(), String> {
    check(
        value == "operator" || is_model_id(value),
        "the reviewer must be provider/model@version or operator",
    )
}

/// A free identifier: Spillway keeps no list of languages. `none` when the task has none.
pub fn language(value: &str) -> Result<(), String> {
    check(
        is_name(value, 32, "+#._-") && !value.chars().any(|c| c.is_ascii_uppercase()),
        "the language must be 1 to 32 lower-case letters, digits or + # . _ -",
    )
}

/// An attempt or approval identifier, as `journal::new_id` makes them.
pub fn id(value: &str) -> Result<(), String> {
    check(
        is_name(value, 64, "-"),
        "an identifier is 1 to 64 letters, digits or -",
    )
}

/// Characters that move the cursor, hide text or reorder it on a terminal.
pub fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Free text on one line: who approved, and why.
fn line(value: &str, max: usize, what: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > max || value.chars().any(is_unsafe_char) {
        return Err(format!(
            "{what} must be one line of 1 to {max} printable characters"
        ));
    }
    Ok(())
}

pub fn approver(value: &str) -> Result<(), String> {
    line(value, 64, "the approver")
}

pub fn reason(value: &str) -> Result<(), String> {
    line(value, MAX_REASON_CHARS, "the reason")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn table(check: fn(&str) -> Result<(), String>, good: &[&str], bad: &[&str]) {
        for value in good {
            assert!(check(value).is_ok(), "{value:?} refused");
        }
        for value in bad {
            assert!(check(value).is_err(), "{value:?} accepted");
        }
    }

    #[test]
    fn levels_are_bounded_and_positive() {
        assert!(level(1).is_ok() && level(MAX_LEVEL).is_ok());
        assert!(level(0).is_err() && level(MAX_LEVEL + 1).is_err());
    }

    #[test]
    fn enumerations_refuse_anything_else() {
        assert!(one_of("--type", "code", &TYPES).is_ok());
        assert!(one_of("--type", "review", &TYPES).is_err());
        assert!(one_of("--agent", "review-release", &AGENTS).is_ok());
        assert!(one_of("--agent", "", &AGENTS).is_err());
    }

    #[test]
    fn identifiers_follow_their_patterns() {
        let long = "a".repeat(201);
        table(
            task,
            &["T1", "ABC-12", "card#4", "a.b_c"],
            &["", "-x", "a b", "a;b", "a/b", "$(id)", "a\n", "é", &long],
        );
        table(
            repo,
            &["acme/demo", "acme/.github", "group/sub/repo"],
            &["demo", "a/", "/b", "a/..", "a/-b", "a b/c", "a/b\n", &long],
        );
        table(model, &["acme/m-1@2"], &["operator", "m@1", "a/b@1;id"]);
        table(reviewer, &["operator", "acme/m-1@2"], &["me", ""]);
        table(
            language,
            &["rust", "c++", "c#", "none", "objective-c"],
            &["", "Rust", "a b", "+x", &long],
        );
        table(id, &["20261222T101530123Z-abc123"], &["", "a b", "../x"]);
    }

    #[test]
    fn free_text_is_one_printable_line() {
        let long = "x".repeat(501);
        table(
            reason,
            &["Touches secrets: validation requise"],
            &["", "  ", "a\nb", "a\u{1b}[2J", "a\u{202e}b", &long],
        );
        table(approver, &["Jane Doe"], &[&"x".repeat(65)]);
    }
}
