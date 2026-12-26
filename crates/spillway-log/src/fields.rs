//! Validation of every value of the journal. Values may come from a model's output: each is
//! matched against a pattern with a bounded length, and none is ever repeated in an error.
//! The same rules apply when writing and when reading the journal back.

use spillway_common::request::is_model_id;
use spillway_common::secrets::{entropy, has_credential_shape};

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
pub const AGENTS: [&str; 12] = [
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
    "review-accessibility",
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

/// Long random strings from this length on.
const RANDOM_CHARS: usize = 32;

/// Refuse free text that holds what is obviously a secret. For what is being written only: a
/// journal read back keeps what it has. The message never holds the value.
pub fn secret_free(option: &str, value: &str) -> Result<(), String> {
    check(
        !has_credential_shape(value) && !value.split_whitespace().any(is_random_word),
        &format!(
            "{option} seems to hold a secret (private key, token or long random string): \
             nothing was recorded; describe it without its value"
        ),
    )
}

/// Whether a word holds a long random string. Commit and content hashes, UUIDs, identifiers,
/// paths and branch names are ordinary words of a reason.
fn is_random_word(word: &str) -> bool {
    let separator = |c: char| !(c.is_ascii_alphanumeric() || "_-+".contains(c));
    let parts = word.split(separator).any(|part| {
        if part.len() < RANDOM_CHARS {
            return false;
        }
        if part.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return !is_hash_or_uuid(part)
                && part.chars().any(|c| c.is_ascii_digit())
                && part.chars().any(|c| c.is_ascii_alphabetic())
                && entropy(part) >= 3.0;
        }
        mixed(part) && entropy(part) >= 4.0
    });
    // Base64 holds '/', which the split above cuts: its '+' and '=' tell it from a path.
    let base64 = word.len() >= RANDOM_CHARS
        && !word.contains("://")
        && (word.contains('+') || word.ends_with('='))
        && mixed(word)
        && entropy(word) >= 4.2;
    parts || base64
}

/// Upper and lower case, and more than the single digit of a `V2` in a long name.
fn mixed(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_uppercase())
        && text.chars().any(|c| c.is_ascii_lowercase())
        && text.chars().filter(char::is_ascii_digit).count() >= 2
}

/// A full Git or SHA-256 hash, or a UUID.
fn is_hash_or_uuid(text: &str) -> bool {
    let groups: Vec<usize> = text.split('-').map(str::len).collect();
    matches!(groups[..], [40] | [64] | [8, 4, 4, 4, 12])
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
    fn obvious_secrets_are_refused_and_never_repeated() {
        // Built here, so that no scanner takes the source for a leak.
        let random = "q7Rk2mXv9TzL4bNc8WdH3sJf6PgY1aEu5Qo0";
        let secrets = [
            "-----BEGIN RSA PRIVATE KEY----- MIIEow".to_string(),
            "-----BEGIN PGP PRIVATE KEY BLOCK-----".to_string(),
            format!("the token ghp_{random} expired"),
            format!("glpat-{}", &random[..20]),
            format!("AKIA{}", "ABCDEFGHIJKLMNOP"),
            format!("key=sk-{random}"),
            format!("got {random}."),
            format!("see https://example.com/reset?code={random}"),
            "clone https://bob:hunter2@example.com/a.git".to_string(),
            "api key 9f8e7d6c5b4a39281706f5e4d3c2b1a0".to_string(),
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCY+9aQ2mZ1".to_string(),
        ];
        for secret in &secrets {
            let error = secret_free("--reason", secret).unwrap_err();
            assert!(error.contains("--reason"), "{error}");
            let leaked = secret.split_whitespace().filter(|w| w.len() > 8);
            assert!(!leaked.into_iter().any(|w| error.contains(w)), "{error}");
        }
    }

    #[test]
    fn ordinary_words_of_a_reason_are_not_secrets() {
        for reason in [
            "changes authentication and secrets handling",
            "regression of 4090f58c2a1b9d7e6f5a4b3c2d1e0f9a8b7c6d5e",
            "4090f58..f0e8c5d, then 4090f58c2a1b9d7e6f5a4b3c2d1e0f9a8b7c6d5e..HEAD",
            "image sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "run 123e4567-e89b-12d3-a456-426614174000",
            "after attempt 20261222T101530123Z-abc123 and apr-20261222T101530123Z-9f8e7d",
            "see https://github.com/acme/demo/pull/42#issuecomment-1234567890",
            "https://example.com/a/very/long/path/with-many-segments-2026?tab=files",
            "branch claude/project-thread-bg2tac-flaky-tests-2026",
            "crates/spillway-env/src/workspaces/approval.rs",
            "TestUserProfileServiceV2HandlesRetriesCorrectly fails",
            "model anthropic/claude-sonnet-5-6@5.6, task T-1234",
            "Jane Doe",
        ] {
            assert_eq!(secret_free("--reason", reason), Ok(()), "{reason}");
        }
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
