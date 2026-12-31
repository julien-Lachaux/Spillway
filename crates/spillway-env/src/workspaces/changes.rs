//! `workspace.changes`: what the branch of a workspace holds beyond its base.

use serde::Serialize;
use spillway_common::envelope::ContractError;

use super::git::Git;
use super::{up, Context, Output};

#[derive(Debug, Serialize)]
pub struct Changes {
    pub slug: String,
    /// The head of the worktree.
    pub commit: String,
    /// The first line of its message: text of whoever wrote it.
    pub subject: String,
    /// No uncommitted or untracked change.
    pub clean: bool,
    /// The files with such a change, which no commit holds.
    pub dirty_files: u32,
    /// How many commits the base does not have.
    pub commits: u64,
    /// Committed since the branch left its base.
    pub files: Vec<FileChange>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    /// `null` for a binary file.
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

pub async fn run(context: &Context<'_>, slug: &str, base: &str) -> Result<Output, ContractError> {
    let record = context.store.load(slug)?;
    let project = up::present_worktree(context, &record).await?;
    let git = Git::new(context.machine)?;
    // What the forge has, when it is known: the clone's own branch may be old.
    let remote = format!("refs/remotes/origin/{base}");
    let base = if git.has_ref(&project.repo, &remote).await.unwrap_or(false) {
        git.commit_of(&project.repo, &remote).await?
    } else {
        git.commit_of(&project.repo, base).await?
    };
    let commit = git.commit_of(&record.worktree, "HEAD").await?;
    let subject = git.subject(&record.worktree, &commit).await?;
    let dirty_files = git.dirty_files(&record.worktree).await?;
    let commits = git.count(&record.worktree, &base, &commit).await?;
    let files = git.numstat(&record.worktree, &base, &commit).await?;
    Ok(Output::Changes(Changes {
        slug: record.slug,
        commit,
        subject,
        clean: dirty_files == 0,
        dirty_files,
        commits,
        files,
    }))
}

/// `git diff --numstat -z --no-renames`.
pub fn parse_numstat(bytes: &[u8]) -> Vec<FileChange> {
    bytes
        .split(|b| *b == 0)
        .filter_map(|entry| {
            let mut fields = entry.splitn(3, |b| *b == b'\t');
            let mut count = || {
                let field = fields.next()?;
                Some(std::str::from_utf8(field).ok()?.parse::<u64>().ok())
            };
            let (added, removed) = (count()?, count()?);
            Some(FileChange {
                path: String::from_utf8_lossy(fields.next()?).into_owned(),
                added,
                removed,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_entries_are_read_binaries_and_odd_names_included() {
        let found = parse_numstat(b"3\t1\ta b\0-\t-\timg\0 2\0junk\0");
        assert_eq!(
            found,
            [
                FileChange {
                    path: "a b".into(),
                    added: Some(3),
                    removed: Some(1)
                },
                FileChange {
                    path: "img".into(),
                    added: None,
                    removed: None
                },
            ]
        );
    }
}
