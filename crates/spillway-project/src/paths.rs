//! Paths read from a file are untrusted: they must stay inside the project on every system.

/// The machine-managed lock file.
pub const LOCK: &str = ".spillway/lock.toml";
/// The project definition, its refused JSON form, and the reaction rules.
pub use spillway_project::definition::{
    DEFINITION_PATH as DEFINITION, RULES_PATH as RULES, STRAY_JSON_PATH as DEFINITION_JSON,
};

/// The person's own prompt, kept by `brief prompt`.
pub use spillway_project::brief::STARTING_PROMPT_PATH as STARTING_PROMPT;

/// Check the path of a managed file: relative to the project root, `/` separators, no way out.
pub fn check_managed(path: &str) -> Result<(), &'static str> {
    if path.is_empty() || path.len() > 1024 {
        return Err("must have 1 to 1024 characters");
    }
    if path.chars().any(char::is_control) {
        return Err("must not contain control characters");
    }
    // `\` and `:` are separators or drive and stream marks on Windows.
    if path.contains(['\\', ':']) {
        return Err("must not contain '\\' or ':'");
    }
    if path.starts_with('/') {
        return Err("must be relative to the project root");
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("must not contain an empty, '.' or '..' segment");
        }
        // Windows drops them, which would turn `.git.` into `.git`.
        if part.ends_with(['.', ' ']) {
            return Err("must not have a segment ending with a dot or a space");
        }
        if part.eq_ignore_ascii_case(".git") {
            return Err("must not be inside a .git folder");
        }
    }
    if [LOCK, DEFINITION, DEFINITION_JSON, RULES, STARTING_PROMPT]
        .iter()
        .any(|p| p.eq_ignore_ascii_case(path))
    {
        return Err("is the lock or a file written by people, never a managed file");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_paths_pass() {
        for p in [
            ".spillway/hooks/pre-push",
            ".claude/agents/reviewer.md",
            "a",
            "été/b c.md",
        ] {
            assert_eq!(check_managed(p), Ok(()), "{p}");
        }
    }

    #[test]
    fn paths_that_could_escape_or_hit_a_reserved_file_are_refused() {
        for p in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a/./b",
            "a//b",
            "a/",
            "C:/x",
            "a\\..\\b",
            "a\nb",
            "a\0b",
            ".git/hooks/pre-push",
            "sub/.GIT/config",
            ".git./config",
            ".git /config",
            ".spillway/lock.toml",
            ".spillway/Project.toml",
            ".spillway/project.json",
            ".spillway/rules.toml",
            ".spillway/starting-prompt.md",
        ] {
            assert!(check_managed(p).is_err(), "{p:?}");
        }
        assert!(check_managed(&"a".repeat(1025)).is_err());
    }
}
