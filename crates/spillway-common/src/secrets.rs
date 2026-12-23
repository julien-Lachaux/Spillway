//! What a secret looks like, shared by the checks that refuse or report one. Heuristics: a safety
//! net, not a guarantee.

use std::collections::HashMap;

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

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// A private key header, a URL with a password, or a well-known token prefix.
pub fn has_credential_shape(value: &str) -> bool {
    is_private_key(value)
        || has_url_password(value)
        || PREFIXES.iter().any(|&(p, n)| has_token(value, p, n))
}

pub fn is_private_key(value: &str) -> bool {
    value.split_once("-----BEGIN ").is_some_and(|(_, rest)| {
        // PGP armours add "BLOCK".
        rest.contains("PRIVATE KEY-----") || rest.contains("PRIVATE KEY BLOCK-----")
    })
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

/// Shannon entropy, in bits per character.
pub fn entropy(text: &str) -> f64 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_shapes() {
        for value in [
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            "-----BEGIN PGP PRIVATE KEY BLOCK-----",
            "https://user:hunter2@example.com/x",
            "see ghp_0123456789abcdefABCD there",
        ] {
            assert!(has_credential_shape(value), "{value}");
        }
        for value in [
            "-----BEGIN CERTIFICATE-----",
            "https://user@example.com/a:b",
            "task-0123456789012345678901234567890",
        ] {
            assert!(!has_credential_shape(value), "{value}");
        }
    }
}
