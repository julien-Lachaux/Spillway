//! Git, run on clones whose content and branches are untrusted: fixed options first, no hook of
//! the repository, no remote helper that runs a command, and no option made from a value.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::clean_text;

use super::changes::{parse_numstat, FileChange};
use super::exec::{self, Captured, Spec};
use crate::machine::Machine;
use crate::repo::url;

pub(super) const LOCAL_LIMIT: Duration = Duration::from_secs(120);
const FETCH_LIMIT: Duration = Duration::from_secs(120);
const MAX_OUTPUT: u64 = 32 << 20;
const MAX_REF_BYTES: usize = 200;
const SAFE_OPTIONS: [&str; 8] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "core.quotePath=true",
];
const SAFE_ENV: [(&str, &str); 3] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_SSH_COMMAND", "ssh -o BatchMode=yes"),
    ("GIT_OPTIONAL_LOCKS", "0"),
];

pub(super) fn failure(message: impl AsRef<str>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, clean_text(message.as_ref(), 500))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: PathBuf,
    pub branch: Option<String>,
}

pub struct Git<'a> {
    machine: &'a Machine,
    program: PathBuf,
}

impl<'a> Git<'a> {
    pub fn new(machine: &'a Machine) -> Result<Self, ContractError> {
        let program = machine
            .program("git")
            .ok_or_else(|| failure("git is not installed"))?;
        Ok(Self { machine, program })
    }

    async fn run(
        &self,
        dir: &Path,
        args: &[&OsStr],
        limit: Duration,
    ) -> Result<Captured, ContractError> {
        self.run_with(dir, args, &[], limit).await
    }

    /// [`Self::run`] with more variables.
    pub(super) async fn run_with(
        &self,
        dir: &Path,
        args: &[&OsStr],
        env: &[(&str, &str)],
        limit: Duration,
    ) -> Result<Captured, ContractError> {
        let env = [&SAFE_ENV[..], env].concat();
        let mut all: Vec<&OsStr> = SAFE_OPTIONS.iter().map(OsStr::new).collect();
        all.extend_from_slice(args);
        let spec = Spec {
            program: &self.program,
            args: &all,
            cwd: dir,
            env: &env,
            limit,
        };
        exec::capture(self.machine, &spec, MAX_OUTPUT)
            .await
            .map_err(|why| failure(format!("git: {why}")))
    }

    async fn local(&self, dir: &Path, args: &[&str]) -> Result<Captured, ContractError> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.run(dir, &args, LOCAL_LIMIT).await
    }

    /// The first line of a command that may fail without it being an error.
    async fn line(&self, dir: &Path, args: &[&str]) -> Result<Option<String>, ContractError> {
        let done = self.local(dir, args).await?;
        let text = String::from_utf8_lossy(&done.stdout);
        let line = text.lines().next().unwrap_or_default().trim();
        Ok((done.code == Some(0) && !line.is_empty()).then(|| line.to_string()))
    }

    /// A branch name Git accepts and that cannot be read as anything else.
    pub async fn check_branch(&self, dir: &Path, branch: &str) -> Result<(), ContractError> {
        let invalid =
            || ContractError::new(ErrorCode::InvalidBranch, "this is not a valid branch name");
        if !is_plain_ref(branch) || branch == "HEAD" {
            return Err(invalid());
        }
        let full = format!("refs/heads/{branch}");
        let done = self.local(dir, &["check-ref-format", &full]).await?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(invalid()),
        }
    }

    pub async fn has_ref(&self, dir: &Path, name: &str) -> Result<bool, ContractError> {
        let done = self
            .local(dir, &["show-ref", "--quiet", "--verify", name])
            .await?;
        Ok(done.code == Some(0))
    }

    /// The commit a ref given by the caller points to.
    pub async fn commit_of(&self, dir: &Path, name: &str) -> Result<String, ContractError> {
        let unknown = || ContractError::invalid("`base` does not name a commit of this repository");
        if !is_plain_ref(name) {
            return Err(unknown());
        }
        let spec = format!("{name}^{{commit}}");
        let args = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ];
        self.line(dir, &args).await?.ok_or_else(unknown)
    }

    /// Where new branches start: the default branch of the remote, else the clone's branch.
    pub async fn default_start(&self, dir: &Path) -> Result<String, ContractError> {
        let remote = ["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"];
        match self.line(dir, &remote).await? {
            Some(name) => Ok(name),
            None => Ok("HEAD".into()),
        }
    }

    /// A setting of the clone, shared by its worktrees.
    pub async fn config(&self, repo: &Path, key: &str) -> Result<Option<String>, ContractError> {
        self.line(repo, &["config", "--local", "--get", key]).await
    }

    /// Which repository a clone is of (`github.com/owner/repo`); `None` when its origin does not
    /// tell. The stored value: `remote get-url` would apply the rewrites of the configuration.
    pub async fn repository(&self, repo: &Path) -> Result<Option<String>, ContractError> {
        // Without its own `.git`, Git would answer for a repository above.
        if !repo.join(".git").exists() {
            return Ok(None);
        }
        let origin = self.config(repo, "remote.origin.url").await?;
        Ok(origin.as_deref().and_then(url::identity))
    }

    /// `key` and `value` are ours or checked by the caller: neither can be an option.
    pub async fn set_config(
        &self,
        repo: &Path,
        key: &str,
        value: &str,
    ) -> Result<(), ContractError> {
        let args = ["config", "--local", "--replace-all", key, value];
        let done = self.local(repo, &args).await?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(failure(format!("git config: {}", done.stderr))),
        }
    }

    /// Fetch `origin` when there is one. `Ok(false)`: it did not work.
    pub async fn fetch(&self, dir: &Path) -> Result<bool, ContractError> {
        if self
            .line(dir, &["remote", "get-url", "origin"])
            .await?
            .is_none()
        {
            return Ok(true);
        }
        let args = [
            OsStr::new("fetch"),
            OsStr::new("--quiet"),
            OsStr::new("origin"),
        ];
        let done = self.run(dir, &args, FETCH_LIMIT).await;
        Ok(done.is_ok_and(|d| d.code == Some(0)))
    }

    /// What `origin` has now, asked with the deploy key: branches, and heads of pull or merge
    /// requests. Nothing is fetched.
    pub async fn remote_refs(&self, repo: &Path) -> Result<Vec<RemoteRef>, ContractError> {
        let mut args: Vec<&OsStr> = ["ls-remote", "--quiet", "origin"].map(OsStr::new).to_vec();
        args.extend(REMOTE_PATTERNS.map(OsStr::new));
        let done = self.run(repo, &args, FETCH_LIMIT).await?;
        match done.code {
            Some(0) => Ok(parse_remote_refs(&String::from_utf8_lossy(&done.stdout))),
            _ => Err(failure(format!("git ls-remote: {}", done.stderr))),
        }
    }

    /// `git worktree add` at a commit, without a branch.
    pub async fn add_detached(
        &self,
        repo: &Path,
        path: &Path,
        commit: &str,
    ) -> Result<(), ContractError> {
        let mut args: Vec<&OsStr> = ["worktree", "add", "--quiet", "--detach"]
            .map(OsStr::new)
            .to_vec();
        // `path` is absolute and `commit` an identifier: neither can be an option.
        args.extend([path.as_os_str(), OsStr::new(commit)]);
        let done = self.run(repo, &args, LOCAL_LIMIT).await?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(failure(format!("git worktree add: {}", done.stderr))),
        }
    }

    /// The worktrees of a clone, the clone itself first.
    pub async fn worktrees(&self, repo: &Path) -> Result<Vec<WorktreeEntry>, ContractError> {
        let done = self
            .local(repo, &["worktree", "list", "--porcelain", "-z"])
            .await?;
        if done.code != Some(0) {
            return Err(failure(format!("git worktree list: {}", done.stderr)));
        }
        Ok(parse_worktrees(&done.stdout))
    }

    /// `git worktree add`, with the branch new (`from`) or existing.
    pub async fn add_worktree(
        &self,
        repo: &Path,
        path: &Path,
        branch: &str,
        from: Option<(&str, bool)>,
    ) -> Result<(), ContractError> {
        let mut args: Vec<&OsStr> = ["worktree", "add", "--quiet"].map(OsStr::new).to_vec();
        match from {
            // `path` is absolute and `start` a ref or a commit: neither can be an option.
            Some((start, track)) => {
                if track {
                    args.push(OsStr::new("--track"));
                } else {
                    args.push(OsStr::new("--no-track"));
                }
                args.extend([OsStr::new("-b"), OsStr::new(branch), path.as_os_str()]);
                args.push(OsStr::new(start));
            }
            None => args.extend([path.as_os_str(), OsStr::new(branch)]),
        }
        let done = self.run(repo, &args, LOCAL_LIMIT).await?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(failure(format!("git worktree add: {}", done.stderr))),
        }
    }

    pub async fn remove_worktree(
        &self,
        repo: &Path,
        path: &Path,
        force: bool,
    ) -> Result<(), ContractError> {
        let mut args: Vec<&OsStr> = ["worktree", "remove"].map(OsStr::new).to_vec();
        if force {
            args.push(OsStr::new("--force"));
        }
        args.extend([OsStr::new("--"), path.as_os_str()]);
        let done = self.run(repo, &args, LOCAL_LIMIT).await?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(failure(format!("git worktree remove: {}", done.stderr))),
        }
    }

    pub async fn prune_worktrees(&self, repo: &Path) -> Result<(), ContractError> {
        self.local(repo, &["worktree", "prune"]).await?;
        Ok(())
    }

    /// The content of the file `path` in `commit`. `None`: no such entry. `Some(None)`: not a
    /// plain file of at most `max` bytes. `commit` is an identifier and `path` is checked by
    /// the caller.
    pub async fn file_at(
        &self,
        repo: &Path,
        commit: &str,
        path: &str,
        max: u64,
    ) -> Result<Option<Option<Vec<u8>>>, ContractError> {
        let args = [
            "--literal-pathspecs",
            "ls-tree",
            "-l",
            "-z",
            commit,
            "--",
            path,
        ];
        let done = self.local(repo, &args).await?;
        if done.code != Some(0) {
            return Err(failure(format!("git ls-tree: {}", done.stderr)));
        }
        let entry = String::from_utf8_lossy(&done.stdout);
        let Some(header) = entry.split(['\t', '\0']).next().filter(|h| !h.is_empty()) else {
            return Ok(None);
        };
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [mode, _, id, size] = fields[..] else {
            return Err(failure("git ls-tree: unexpected answer"));
        };
        if !mode.starts_with("100") || size.parse::<u64>().map_or(true, |s| s > max) {
            return Ok(Some(None));
        }
        let done = self.local(repo, &["cat-file", "blob", id]).await?;
        match done.code {
            Some(0) => Ok(Some(Some(done.stdout))),
            _ => Err(failure(format!("git cat-file: {}", done.stderr))),
        }
    }

    /// The files `head` changes since it left `base`, with their added and removed lines.
    pub async fn numstat(
        &self,
        worktree: &Path,
        base: &str,
        head: &str,
    ) -> Result<Vec<FileChange>, ContractError> {
        // Both are commit identifiers: neither can be an option.
        let range = format!("{base}...{head}");
        let args = [
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            &range,
            "--",
        ];
        let done = self.local(worktree, &args).await?;
        if done.code != Some(0) {
            return Err(failure(format!("git diff: {}", done.stderr)));
        }
        Ok(parse_numstat(&done.stdout))
    }

    /// How many commits `head` has and `base` does not.
    pub async fn count(
        &self,
        worktree: &Path,
        base: &str,
        head: &str,
    ) -> Result<u64, ContractError> {
        // Both are commit identifiers: neither can be an option.
        let range = format!("{base}..{head}");
        let done = self
            .local(worktree, &["rev-list", "--count", &range, "--"])
            .await?;
        std::str::from_utf8(&done.stdout)
            .ok()
            .filter(|_| done.code == Some(0))
            .and_then(|n| n.trim().parse().ok())
            .ok_or_else(|| failure(format!("git rev-list: {}", done.stderr)))
    }

    /// Whether Git ignores this file of the worktree; not one that it tracks.
    pub async fn is_ignored(&self, worktree: &Path, path: &str) -> Result<bool, ContractError> {
        let args = ["check-ignore", "--quiet", "--", path];
        let done = self.local(worktree, &args).await?;
        match done.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(failure(format!("git check-ignore: {}", done.stderr))),
        }
    }

    /// Number of changed or untracked files.
    pub async fn dirty_files(&self, worktree: &Path) -> Result<u32, ContractError> {
        let args = ["status", "--porcelain", "--untracked-files=all"];
        let done = self.local(worktree, &args).await?;
        if done.code != Some(0) {
            return Err(failure(format!("git status: {}", done.stderr)));
        }
        // One line per file: names with a line ending are quoted.
        let lines = done.stdout.iter().filter(|b| **b == b'\n').count();
        Ok(u32::try_from(lines).unwrap_or(u32::MAX))
    }

    /// The first line of the message of `commit`; empty without one.
    pub async fn subject(&self, dir: &Path, commit: &str) -> Result<String, ContractError> {
        let args = ["log", "-1", "--format=%s", commit, "--"];
        Ok(self.line(dir, &args).await?.unwrap_or_default())
    }

    /// Commits missing from the upstream; `None` without one.
    pub async fn ahead(&self, worktree: &Path) -> Result<Option<u32>, ContractError> {
        let args = ["rev-list", "--count", "@{upstream}..HEAD"];
        Ok(self
            .line(worktree, &args)
            .await?
            .and_then(|n| n.parse().ok()))
    }
}

/// Branches, then how the known forges name the head of a pull request.
const REMOTE_PATTERNS: [&str; 3] = [
    "refs/heads/*",
    "refs/pull/*/head",
    "refs/merge-requests/*/head",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteRef {
    Branch { name: String, commit: String },
    PullRequest { number: u64, commit: String },
}

/// A full commit identifier, SHA-1 or SHA-256.
pub fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn parse_remote_refs(text: &str) -> Vec<RemoteRef> {
    text.lines()
        .filter_map(|line| {
            let (commit, name) = line.split_once('\t')?;
            if !is_commit(commit) || !is_plain_ref(name) {
                return None;
            }
            let commit = commit.to_string();
            if let Some(name) = name.strip_prefix("refs/heads/") {
                let name = name.to_string();
                return Some(RemoteRef::Branch { name, commit });
            }
            let number = name
                .strip_prefix("refs/pull/")
                .or_else(|| name.strip_prefix("refs/merge-requests/"))?
                .strip_suffix("/head")?
                .parse()
                .ok()?;
            Some(RemoteRef::PullRequest { number, commit })
        })
        .collect()
}

fn is_plain_ref(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_REF_BYTES
        && !name.starts_with('-')
        && !name.contains("@{")
        && !name.chars().any(char::is_control)
}

fn parse_worktrees(bytes: &[u8]) -> Vec<WorktreeEntry> {
    let mut found: Vec<WorktreeEntry> = Vec::new();
    for field in bytes.split(|b| *b == 0) {
        if let Some(path) = field.strip_prefix(b"worktree ") {
            found.push(WorktreeEntry {
                path: path_of(path),
                branch: None,
            });
        } else if let (Some(name), Some(last)) = (field.strip_prefix(b"branch "), found.last_mut())
        {
            let name = String::from_utf8_lossy(name);
            let name = name.strip_prefix("refs/heads/").unwrap_or(&name);
            last.branch = Some(name.to_string());
        }
    }
    found
}

#[cfg(unix)]
pub(super) fn path_of(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
pub(super) fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktrees_are_read_from_the_porcelain_form() {
        let text = b"worktree /r\0HEAD abc\0branch refs/heads/main\0\0\
                     worktree /w/a b\0HEAD abc\0detached\0\0";
        let found = parse_worktrees(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].branch.as_deref(), Some("main"));
        assert_eq!(
            (found[1].path.as_path(), found[1].branch.as_deref()),
            (Path::new("/w/a b"), None)
        );
    }

    #[test]
    fn remote_refs_are_branches_and_pull_requests() {
        let id = "0123456789abcdef0123456789abcdef01234567";
        let text = format!(
            "{id}\trefs/heads/fix/login\n{id}\trefs/pull/12/head\n\
             {id}\trefs/merge-requests/3/head\n{id}\trefs/pull/x/head\n\
             --evil\trefs/heads/a\n{id}\trefs/tags/v1\nnoise\n"
        );
        let commit = id.to_string();
        assert_eq!(
            parse_remote_refs(&text),
            [
                RemoteRef::Branch {
                    name: "fix/login".into(),
                    commit: commit.clone()
                },
                RemoteRef::PullRequest {
                    number: 12,
                    commit: commit.clone()
                },
                RemoteRef::PullRequest { number: 3, commit },
            ]
        );
    }

    #[test]
    fn a_ref_cannot_be_an_option_or_a_lookup() {
        for bad in [
            "",
            "-f",
            "--upload-pack=x",
            "@{-1}",
            "a\nb",
            &"a".repeat(201),
        ] {
            assert!(!is_plain_ref(bad), "{bad:?}");
        }
        assert!(is_plain_ref("fix/login"));
    }
}
