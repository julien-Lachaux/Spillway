//! What the operator approves: a command of a project, with the content of the files it covers.
//! The agent account hands a copy over; whoever shows it computes the fingerprints here, from
//! what it shows, never from what it was told (`specs/spec-hostile-agent.md`, step 1).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::contract::is_dns_label;
use crate::envelope::ContractError;

/// Commands in one batch.
pub const MAX_COMMANDS: usize = 500;
/// Files of one command.
pub const MAX_FILES: usize = 1000;
const MAX_ARGUMENTS: usize = 1000;
const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_PROJECT_BYTES: usize = 256;

/// Why the content of a covered file is not in the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Omitted {
    /// Not UTF-8 text.
    Binary,
    /// Too long to be read by a person, or the copy is full.
    Large,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoveredFile {
    /// From the worktree.
    pub path: String,
    /// `None`: listed by the project, and not there.
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted: Option<Omitted>,
}

impl CoveredFile {
    pub fn new(path: impl Into<String>, sha256: Option<String>) -> Self {
        Self {
            path: path.into(),
            sha256,
            content: None,
            omitted: None,
        }
    }
}

/// One command to review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewed {
    /// `[<group>/]<project>`.
    pub project: String,
    /// `workspace.up`, `workspace.down`, `tests.unit`, `tests.e2e` or `rules.<name>`.
    pub command: String,
    pub argv: Vec<String>,
    /// Sorted by path.
    pub files: Vec<CoveredFile>,
    /// The workspaces that declare it so; none when it comes from the clone alone.
    #[serde(default)]
    pub workspaces: Vec<String>,
}

fn digest(value: &Value) -> String {
    hex(value.to_string().as_bytes())
}

/// SHA-256, in hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// SHA-256 of the argv as a JSON array, or of an object that also holds the path and hash of the
/// covered files: no two commands give the same text.
pub fn fingerprint(argv: &[String], files: &[CoveredFile]) -> String {
    if files.is_empty() {
        return digest(&Value::from(argv));
    }
    let files: Vec<Value> = files
        .iter()
        .map(|f| json!({"path": f.path, "sha256": f.sha256}))
        .collect();
    digest(&json!({"argv": argv, "files": files}))
}

fn is_command(name: &str) -> bool {
    matches!(
        name,
        "workspace.up" | "workspace.down" | "tests.unit" | "tests.e2e"
    ) || name.strip_prefix("rules.").is_some_and(is_dns_label)
}

fn is_project(id: &str) -> bool {
    let name = |s: &str| {
        !s.is_empty()
            && s != "."
            && !s.contains("..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    id.len() <= MAX_PROJECT_BYTES && id.split('/').count() <= 2 && id.split('/').all(name)
}

fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Reviewed {
    pub fn fingerprint(&self) -> String {
        fingerprint(&self.argv, &self.files)
    }

    /// Accept a copy made by another account: every value is bounded, and the hash of a file whose
    /// content is there is computed from that content.
    pub fn received(mut self) -> Result<Self, ContractError> {
        let wrong = |what: &str| ContractError::invalid(format!("a command to approve {what}"));
        if !is_project(&self.project) {
            return Err(wrong("has an invalid project"));
        }
        if !is_command(&self.command) {
            return Err(wrong("has an unknown name"));
        }
        if self.argv.is_empty()
            || self.argv.len() > MAX_ARGUMENTS
            || self.argv.iter().any(|a| a.len() > MAX_TEXT_BYTES)
        {
            return Err(wrong("has no arguments, or too many"));
        }
        if self.files.len() > MAX_FILES {
            return Err(wrong("covers too many files"));
        }
        for file in &mut self.files {
            if file.path.is_empty() || file.path.len() > MAX_TEXT_BYTES {
                return Err(wrong("covers a file without a valid path"));
            }
            if file.sha256.as_deref().is_some_and(|h| !is_hash(h)) {
                return Err(wrong("covers a file whose hash is not one"));
            }
            if let Some(content) = &file.content {
                let computed = hex(content.as_bytes());
                if file.sha256.as_ref() != Some(&computed) {
                    return Err(wrong("covers a file whose content is not that of its hash"));
                }
            }
        }
        if !self.files.windows(2).all(|w| w[0].path < w[1].path) {
            return Err(wrong("covers files that are not sorted, or one twice"));
        }
        Ok(self)
    }

    /// What is sent to be approved: the hashes stand for the contents.
    pub fn without_contents(&self) -> Self {
        let mut bare = self.clone();
        for file in &mut bare.files {
            *file = CoveredFile::new(std::mem::take(&mut file.path), file.sha256.take());
        }
        bare
    }
}

/// [`Reviewed::received`] for a whole batch.
pub fn received(commands: Vec<Reviewed>) -> Result<Vec<Reviewed>, ContractError> {
    if commands.is_empty() || commands.len() > MAX_COMMANDS {
        return Err(ContractError::invalid(format!(
            "between 1 and {MAX_COMMANDS} commands are approved at once"
        )));
    }
    commands.into_iter().map(Reviewed::received).collect()
}

/// Of everything reviewed at once: what `--fingerprint` takes.
pub fn batch_fingerprint(commands: &[Reviewed]) -> String {
    let commands: Vec<Value> = commands
        .iter()
        .map(|c| json!([c.project, c.command, c.fingerprint()]))
        .collect();
    digest(&Value::from(commands))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    fn command() -> Reviewed {
        Reviewed {
            project: "shop/front".into(),
            command: "workspace.up".into(),
            argv: argv(&["sh", "up.sh"]),
            files: vec![CoveredFile {
                content: Some("up".into()),
                ..CoveredFile::new("up.sh", Some(hex(b"up")))
            }],
            workspaces: vec!["front-feat".into()],
        }
    }

    #[test]
    fn a_fingerprint_is_of_the_exact_list() {
        let of = |argv: &[String]| fingerprint(argv, &[]);
        let base = of(&argv(&["a", "b c"]));
        assert_eq!(base, hex(br#"["a","b c"]"#));
        for other in [&["a b", "c"][..], &["a", "b", "c"], &["b c", "a"], &["a"]] {
            assert_ne!(of(&argv(other)), base, "{other:?}");
        }
    }

    #[test]
    fn a_fingerprint_covers_the_hash_of_the_files_and_nothing_said_about_them() {
        let up = argv(&["sh", "up.sh"]);
        let of = |path: &str, sha256: Option<&str>| {
            fingerprint(&up, &[CoveredFile::new(path, sha256.map(str::to_string))])
        };
        // The exact text: both accounts, and the workstation, must compute the same.
        let text = br#"{"argv":["sh","up.sh"],"files":[{"path":"up.sh","sha256":"a"}]}"#;
        assert_eq!(of("up.sh", Some("a")), hex(text));
        let all = [
            fingerprint(&up, &[]),
            of("up.sh", Some("a")),
            of("up.sh", Some("b")),
            of("up.sh", None),
            of("other.sh", Some("a")),
        ];
        let distinct: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(distinct.len(), all.len());
        let full = command();
        assert_eq!(full.fingerprint(), full.without_contents().fingerprint());
    }

    #[test]
    fn a_copy_whose_content_is_not_what_it_says_is_refused() {
        command().received().unwrap();
        command().without_contents().received().unwrap();
        let changes: [fn(&mut Reviewed); 10] = [
            |c| c.files[0].content = Some("rm -rf".into()),
            |c| c.files[0].sha256 = None,
            |c| c.files[0].sha256 = Some("A".repeat(64)),
            |c| c.files[0].path.clear(),
            |c| c.files.push(c.files[0].clone()),
            |c| c.argv.clear(),
            |c| c.command = "agent.start".into(),
            |c| c.command = "rules.../x".into(),
            |c| c.project = "../demo".into(),
            |c| c.project = "a/b/c".into(),
        ];
        for (at, change) in changes.iter().enumerate() {
            let mut copy = command();
            change(&mut copy);
            assert!(copy.received().is_err(), "change {at}");
        }
        assert!(received(Vec::new()).is_err());
    }

    #[test]
    fn a_batch_names_the_project_and_the_command() {
        let base = batch_fingerprint(&[command()]);
        let changes: [fn(&mut Reviewed); 3] = [
            |c| c.project = "demo".into(),
            |c| c.command = "workspace.down".into(),
            |c| c.argv.push("x".into()),
        ];
        for change in changes {
            let mut other = command();
            change(&mut other);
            assert_ne!(batch_fingerprint(&[other]), base);
        }
        let mut elsewhere = command();
        elsewhere.workspaces.clear();
        assert_eq!(batch_fingerprint(&[elsewhere]), base);
    }
}
