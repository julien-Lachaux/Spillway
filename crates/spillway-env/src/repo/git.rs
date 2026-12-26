//! Git on the clones. Repository content and its local configuration are untrusted: no hook, no
//! file system monitor, no prompt, and SSH as configured here.

use std::path::{Path, PathBuf};
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};

use crate::machine::Machine;
use crate::process::{self, Finished};

/// A command on the clone alone.
const LOCAL_LIMIT: Duration = Duration::from_secs(60);
/// A question to the forge.
const REMOTE_LIMIT: Duration = Duration::from_secs(60);
/// Clone and fetch.
pub const TRANSFER_LIMIT: Duration = Duration::from_secs(900);

const VARIABLES: [(&str, &str); 3] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    (
        "GIT_SSH_COMMAND",
        "ssh -o BatchMode=yes -o ConnectTimeout=15",
    ),
    // The refusals of the forge are recognised by their English text.
    ("LC_ALL", "C"),
];
const SAFE_CONFIG: [&str; 4] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
];

/// What the forge says when it does not accept the key.
const REFUSALS: [&str; 4] = [
    "Permission denied (publickey",
    "Repository not found",
    "project you were looking for could not be found",
    "key you are using is not allowed",
];

/// Whether the forge lets the key read.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Accepted,
    Refused,
    /// The question had no answer: network, forge or program.
    Unknown,
}

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

pub struct Git<'a> {
    machine: &'a Machine,
    program: PathBuf,
}

impl<'a> Git<'a> {
    pub fn new(machine: &'a Machine) -> Result<Self, ContractError> {
        let program = machine
            .program("git")
            .ok_or_else(|| failure("Git is not installed"))?;
        Ok(Self { machine, program })
    }

    pub async fn run(
        &self,
        repo: Option<&Path>,
        args: &[&str],
        limit: Duration,
    ) -> Result<Finished, ContractError> {
        let mut all: Vec<&str> = SAFE_CONFIG.to_vec();
        if let Some(repo) = repo {
            let repo = repo
                .to_str()
                .ok_or_else(|| failure("a project folder has an unusual name"))?;
            all.extend(["-C", repo]);
        }
        all.extend(args);
        process::run_with(self.machine, &self.program, &all, limit, &VARIABLES, true)
            .await
            .map_err(|why| failure(format!("git: {why}")))
    }

    pub async fn local(&self, repo: &Path, args: &[&str]) -> Result<Finished, ContractError> {
        self.run(Some(repo), args, LOCAL_LIMIT).await
    }

    /// The output of a command that must succeed.
    pub async fn output(&self, repo: &Path, args: &[&str]) -> Result<String, ContractError> {
        let done = self.local(repo, args).await?;
        if done.code != Some(0) {
            return Err(failure(format!(
                "git {} failed in {}",
                args.first().copied().unwrap_or_default(),
                repo.display()
            )));
        }
        Ok(done.stdout)
    }

    /// One line of output, or nothing.
    pub async fn line(&self, repo: &Path, args: &[&str]) -> Option<String> {
        let done = self.local(repo, args).await.ok()?;
        let line = done.stdout.trim();
        (done.code == Some(0) && !line.is_empty()).then(|| line.to_string())
    }

    pub async fn read_access(&self, remote: &str) -> Result<Read, ContractError> {
        let done = self
            .run(None, &["ls-remote", "--quiet", "--", remote], REMOTE_LIMIT)
            .await?;
        Ok(match done.code {
            Some(0) => Read::Accepted,
            _ if REFUSALS.iter().any(|r| done.stderr.contains(r)) => Read::Refused,
            _ => Read::Unknown,
        })
    }

    /// A read-only key is rejected when the push starts, before any reference is touched: a dry
    /// run to a throwaway reference tests the right to write. `None` on an empty clone.
    pub async fn write_access(&self, repo: &Path) -> Result<Option<bool>, ContractError> {
        if self
            .line(repo, &["rev-parse", "-q", "--verify", "HEAD"])
            .await
            .is_none()
        {
            return Ok(None);
        }
        let push = [
            "push",
            "--quiet",
            "--dry-run",
            "origin",
            "HEAD:refs/heads/spillway-write-check",
        ];
        let done = self.run(Some(repo), &push, REMOTE_LIMIT).await?;
        Ok(Some(done.code == Some(0)))
    }

    /// The paths of the worktrees, the clone first.
    pub async fn worktrees(&self, repo: &Path) -> Result<Vec<PathBuf>, ContractError> {
        let list = self
            .output(repo, &["worktree", "list", "--porcelain", "-z"])
            .await?;
        Ok(list
            .split('\0')
            .filter_map(|field| field.strip_prefix("worktree "))
            .map(PathBuf::from)
            .collect())
    }

    /// Changed or untracked files.
    pub async fn is_dirty(&self, worktree: &Path) -> Result<bool, ContractError> {
        let args = ["status", "--porcelain", "--untracked-files=normal"];
        let done = self.local(worktree, &args).await?;
        // A very long list is cut before the program ends: it is a list all the same.
        if !done.stdout.is_empty() {
            return Ok(true);
        }
        if done.code != Some(0) {
            return Err(failure(format!(
                "cannot read the state of {}",
                worktree.display()
            )));
        }
        Ok(false)
    }
}
