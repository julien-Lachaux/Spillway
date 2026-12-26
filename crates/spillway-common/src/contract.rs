//! The contract between `spillway`, `spillway-orchestrator` and `spillway-env`.
//!
//! One branch of one project gets one workspace: a worktree, a running copy of
//! the app and a URL `https://<slug>.<dev-domain>`. The slug is a DNS label derived
//! from the repository and branch names (spec-spillway-env, decision 2026-12-19).

/// Prefix of every name a workspace owns: containers, volumes, networks, alias,
/// router and route files are named `ws-<slug>...` (decision 2026-12-19).
pub const WORKSPACE_PREFIX: &str = "ws-";

/// Suffix of the web entry point alias on the edge network: `ws-<slug>-web`.
pub const WEB_ALIAS_SUFFIX: &str = "-web";

/// Maximum length of a DNS label (RFC 1123).
pub const DNS_LABEL_MAX: usize = 63;

/// Maximum length of a workspace slug: 53 (decision 2026-12-19, kept when the
/// prefix became `ws-`), so that the alias `ws-<slug>-web` fits in one 63-character
/// DNS label with room to spare.
pub const SLUG_MAX: usize = 53;

/// Length of the hash suffix added to a cut or emptied slug.
const HASH_LEN: usize = 6;

/// Whether `s` is a valid DNS label (RFC 1123): lowercase alphanumerics and `-`,
/// starting and ending with an alphanumeric, at most 63 characters.
pub fn is_dns_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= DNS_LABEL_MAX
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

/// Make `name` DNS-safe: lowercase, every non-alphanumeric becomes `-`,
/// separators collapse and are trimmed. May return an empty string.
fn dns_safe(name: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = true;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep {
            out.push('-');
            prev_sep = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Cut `base` so that `<base>-<hash>` fits in SLUG_MAX, then append the first
/// HASH_LEN hex characters of the FNV-1a hash of `key`.
fn with_hash_suffix(mut base: String, key: &[u8]) -> String {
    let suffix = format!("{:016x}", fnv1a64(key));
    base.truncate(SLUG_MAX - HASH_LEN - 1);
    while base.ends_with('-') {
        base.pop();
    }
    if !base.is_empty() {
        base.push('-');
    }
    base.push_str(&suffix[..HASH_LEN]);
    base
}

/// Derive a slug from a single name (a branch): DNS-safe, at most SLUG_MAX. A
/// long or emptied name is cut and gets a 6-hex-char hash suffix, so two different
/// names never share a slug.
pub fn slugify(branch: &str) -> String {
    let slug = dns_safe(branch);
    if slug.is_empty() || slug.len() > SLUG_MAX {
        with_hash_suffix(slug, branch.as_bytes())
    } else {
        slug
    }
}

/// The workspace slug of `branch` in the repository `repo` (project id
/// `project_id`, e.g. `[<group>/]<project>`): `<repo>-<branch>`, DNS-safe, at most
/// SLUG_MAX. A longer one is cut and ends with a 6-character hash of the project id
/// and the branch name (spec-spillway-env, section 5, decision 2026-12-19).
pub fn workspace_slug(repo: &str, project_id: &str, branch: &str) -> String {
    let slug = dns_safe(&format!("{repo}-{branch}"));
    if slug.is_empty() || slug.len() > SLUG_MAX {
        let key = format!("{project_id}\n{branch}");
        with_hash_suffix(slug, key.as_bytes())
    } else {
        slug
    }
}

/// The slug to use when [`workspace_slug`] is already taken by another branch or repository:
/// the same, with the 6-character hash of the project id and the branch name as a suffix.
pub fn suffixed_workspace_slug(repo: &str, project_id: &str, branch: &str) -> String {
    let key = format!("{project_id}\n{branch}");
    with_hash_suffix(dns_safe(&format!("{repo}-{branch}")), key.as_bytes())
}

/// The base name of everything a workspace owns: `ws-<slug>`.
pub fn workspace_name(slug: &str) -> String {
    format!("{WORKSPACE_PREFIX}{slug}")
}

/// The alias of the workspace's web entry point on the edge network: `ws-<slug>-web`.
pub fn web_alias(slug: &str) -> String {
    format!("{WORKSPACE_PREFIX}{slug}{WEB_ALIAS_SUFFIX}")
}

/// One workspace of a project: slug, branch, public URL and worktree path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub slug: String,
    pub branch: String,
    pub url: String,
    pub worktree: String,
}

impl Workspace {
    /// Build a Workspace, validating the slug and the host.
    pub fn new(slug: &str, branch: &str, host: &str, worktree: &str) -> Result<Self, String> {
        if !is_dns_label(slug) || slug.len() > SLUG_MAX {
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
    fn slug_max_leaves_room_for_the_ws_prefix_and_web_suffix() {
        assert_eq!(SLUG_MAX, 53);
        let slug = "a".repeat(SLUG_MAX);
        assert!(web_alias(&slug).len() <= DNS_LABEL_MAX);
        assert!(is_dns_label(&web_alias(&slug)));
        assert_eq!(
            workspace_name("demo-site-fix-login"),
            "ws-demo-site-fix-login"
        );
        assert_eq!(
            web_alias("demo-site-fix-login"),
            "ws-demo-site-fix-login-web"
        );
    }

    #[test]
    fn workspace_slug_is_repo_then_branch() {
        assert_eq!(
            workspace_slug("demo-site", "github/acme/demo-site", "fix/login"),
            "demo-site-fix-login"
        );
    }

    #[test]
    fn workspace_slug_long_is_cut_with_a_hash_of_project_and_branch() {
        let branch = "feature/a-very-long-branch-name-that-goes-way-beyond-the-limit";
        let a = workspace_slug("demo-site", "grp-a/demo-site", branch);
        let b = workspace_slug("demo-site", "grp-b/demo-site", branch);
        assert_eq!(a.len(), SLUG_MAX);
        assert!(is_dns_label(&a) && is_dns_label(&web_alias(&a)));
        assert!(a.starts_with("demo-site-feature-"));
        // Same repository name in two groups: the hash keeps them apart.
        assert_ne!(a, b);
        // Deterministic: the same inputs give the same slug.
        assert_eq!(a, workspace_slug("demo-site", "grp-a/demo-site", branch));
    }

    #[test]
    fn workspace_slug_at_the_limit_is_kept_as_is() {
        let branch = "b".repeat(SLUG_MAX - "r-".len());
        let s = workspace_slug("r", "r", &branch);
        assert_eq!(s.len(), SLUG_MAX);
        assert_eq!(s, format!("r-{branch}"));
    }

    #[test]
    fn a_taken_slug_gets_a_deterministic_suffix() {
        let taken = workspace_slug("demo", "demo", "feat/x");
        assert_eq!(taken, workspace_slug("demo", "demo", "feat-x"));
        let a = suffixed_workspace_slug("demo", "demo", "feat-x");
        assert!(
            a.starts_with("demo-feat-x-") && a.len() == taken.len() + 7,
            "{a}"
        );
        assert_eq!(a, suffixed_workspace_slug("demo", "demo", "feat-x"));
        assert_ne!(a, suffixed_workspace_slug("demo", "demo", "feat/x"));
        let long = suffixed_workspace_slug("demo", "demo", &"b".repeat(80));
        assert!(long.len() <= SLUG_MAX && is_dns_label(&long));
    }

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
    fn workspace_validates_slug_branch_and_host() {
        let e = Workspace::new(
            "dark-mode",
            "feature/dark-mode",
            "dark-mode.dev.example.com",
            "/wt",
        )
        .unwrap();
        assert_eq!(e.url, "https://dark-mode.dev.example.com");
        assert!(Workspace::new("Bad_Slug", "b", "h", "/w").is_err());
        assert!(Workspace::new("ok", "", "h", "/w").is_err());
        assert!(Workspace::new("ok", "b", "bad host", "/w").is_err());
        assert!(Workspace::new(&"a".repeat(SLUG_MAX + 1), "b", "h", "/w").is_err());
    }
}
