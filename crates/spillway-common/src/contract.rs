//! The contract between `spillway`, `spillway-orchestrator` and `spillway-env`.
//!
//! One branch of one project gets one workspace: a worktree, a running copy of
//! the app and a URL `https://<slug>.<dev-domain>`. The slug is a DNS label derived
//! from the branch name.

/// Maximum length of a workspace slug (a DNS label is capped at 63; we keep
/// headroom for the `env-` container prefix and the domain).
pub const SLUG_MAX: usize = 40;

/// Whether `s` is a valid DNS label (RFC 1123): lowercase alphanumerics and `-`,
/// starting and ending with an alphanumeric, at most 63 characters.
pub fn is_dns_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars().last().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// FNV-1a 64-bit, implemented here so slugs stay stable across Rust versions
/// (std's DefaultHasher is explicitly allowed to change).
fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Derive the workspace slug from a branch name: lowercase, every non-alphanumeric
/// becomes `-`, separators collapse and are trimmed. Long or emptied names are cut
/// and get a 6-hex-char hash suffix so two different branches never collide.
pub fn slugify(branch: &str) -> String {
    let mut slug = String::new();
    let mut prev_sep = true;
    for c in branch.chars() {
        let c = if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            '-'
        };
        if c == '-' {
            if !prev_sep {
                slug.push('-');
            }
            prev_sep = true;
        } else {
            slug.push(c);
            prev_sep = false;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() || slug.len() > SLUG_MAX {
        let suffix = format!("{:016x}", fnv1a64(branch.as_bytes()));
        slug.truncate(SLUG_MAX - 7);
        while slug.ends_with('-') {
            slug.pop();
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&suffix[..6]);
    }
    slug
}

/// One workspace of a project: slug, branch, public URL and worktree path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvInfo {
    pub slug: String,
    pub branch: String,
    pub url: String,
    pub worktree: String,
}

impl EnvInfo {
    /// Build an EnvInfo, validating the slug and the host.
    pub fn new(slug: &str, branch: &str, host: &str, worktree: &str) -> Result<Self, String> {
        if !is_dns_label(slug) {
            return Err(format!("invalid workspace slug: {slug:?}"));
        }
        if branch.is_empty() {
            return Err("empty branch".to_string());
        }
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        {
            return Err(format!("invalid host: {host:?}"));
        }
        Ok(Self {
            slug: slug.to_string(),
            branch: branch.to_string(),
            url: format!("https://{host}"),
            worktree: worktree.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_label_rules() {
        assert!(is_dns_label("a"));
        assert!(is_dns_label("feature-dark-mode"));
        assert!(is_dns_label("x1"));
        assert!(!is_dns_label(""));
        assert!(!is_dns_label("-a"));
        assert!(!is_dns_label("a-"));
        assert!(!is_dns_label("A"));
        assert!(!is_dns_label("a_b"));
        assert!(!is_dns_label(&"a".repeat(64)));
        assert!(is_dns_label(&"a".repeat(63)));
    }

    #[test]
    fn slugify_lowercases_and_dashes() {
        assert_eq!(slugify("feature/Dark_Mode"), "feature-dark-mode");
        assert_eq!(slugify("fix-bug-13"), "fix-bug-13");
    }

    #[test]
    fn slugify_collapses_and_trims() {
        assert_eq!(slugify("--a//b..c--"), "a-b-c");
    }

    #[test]
    fn slugify_long_names_are_cut_with_a_hash_suffix() {
        let long = "feature/a-very-long-branch-name-that-goes-way-beyond-the-limit-of-labels";
        let s = slugify(long);
        assert!(s.len() <= SLUG_MAX);
        assert!(s.ends_with(|c: char| c.is_ascii_hexdigit()));
        assert!(s.chars().rev().take(6).all(|c| c.is_ascii_hexdigit()));
        assert!(s.contains('-'));
    }

    #[test]
    fn slugify_two_long_branches_sharing_a_prefix_do_not_collide() {
        let p = "feature/a-very-long-branch-name-that-goes-way-beyond-the-limit";
        assert_ne!(slugify(&format!("{p}-one")), slugify(&format!("{p}-two")));
    }

    #[test]
    fn slugify_without_usable_characters_still_gets_a_slug() {
        let s = slugify("___");
        assert_eq!(s.len(), 6);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(is_dns_label(&s));
    }

    #[test]
    fn slugify_result_is_a_valid_dns_label() {
        for b in ["main", "Feature/ÉTÉ-2026", "release/v1.2.3", "x"] {
            let s = slugify(b);
            assert!(is_dns_label(&s), "{b:?} -> {s:?}");
        }
    }

    #[test]
    fn env_info_validates_slug_branch_and_host() {
        let e = EnvInfo::new(
            "dark-mode",
            "feature/dark-mode",
            "dark-mode.dev.example.com",
            "/wt",
        )
        .unwrap();
        assert_eq!(e.url, "https://dark-mode.dev.example.com");
        assert!(EnvInfo::new("Bad_Slug", "b", "h", "/w").is_err());
        assert!(EnvInfo::new("ok", "", "h", "/w").is_err());
        assert!(EnvInfo::new("ok", "b", "bad host", "/w").is_err());
    }
}
