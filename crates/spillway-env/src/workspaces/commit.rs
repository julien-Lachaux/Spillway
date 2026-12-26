//! The commit of what an isolated agent left in its worktree, made on the environment once its
//! container is gone (`specs/spec-hostile-agent.md`, step 2): the container never had the Git data.
//!
//! The files are hostile. Git is told where its data is, instead of following what the worktree
//! says, and it never enters a repository found in the worktree: its configuration can name
//! commands to run. The repository's hooks do not run.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::clean_text;

use super::git::{failure, is_commit, path_of, Git, LOCAL_LIMIT};
use crate::machine::read_bounded;

const MAX_MESSAGE_CHARS: usize = 4000;
const MAX_LINK_BYTES: u64 = 4096;
/// Repositories left out one by one; more is not a mistake.
const MAX_NESTED: usize = 100;
/// The mode of a submodule in the index.
const SUBMODULE: &[u8] = b"160000 ";

pub struct Commit<'a> {
    /// The clone, and its linked worktree.
    pub repo: &'a Path,
    pub worktree: &'a Path,
    /// As the agent wrote it: untrusted.
    pub message: &'a str,
    /// The name that authors and commits; the e-mail address stays the environment's. `None`:
    /// both are the environment's.
    pub name: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Committed {
    /// `None`: nothing had changed.
    pub commit: Option<String>,
    /// Repositories inside the worktree, which are not committed.
    pub left_out: Vec<PathBuf>,
}

/// The folder of the clone that holds the Git data of the worktree, found from the clone.
fn data_of(repo: &Path, worktree: &Path) -> Option<PathBuf> {
    let link = worktree.join(".git");
    fs::read_dir(repo.join(".git/worktrees"))
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|data| {
            read_bounded(&data.join("gitdir"), MAX_LINK_BYTES)
                .is_ok_and(|text| path_of(text.trim_ascii_end()) == link)
        })
}

/// A message that Git keeps as it is: no control character but line endings, never empty.
fn message(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|line| clean_text(line, MAX_MESSAGE_CHARS).trim_end().to_string())
        .collect();
    let text: String = lines.join("\n").chars().take(MAX_MESSAGE_CHARS).collect();
    match text.trim() {
        "" => "chore: save the work of the agent".into(),
        text => text.into(),
    }
}

struct Repository<'a> {
    git: &'a Git<'a>,
    worktree: &'a Path,
    env: Vec<(&'static str, &'a str)>,
}

impl Repository<'_> {
    async fn run(&self, args: &[&OsStr]) -> Result<Vec<u8>, ContractError> {
        let done = self
            .git
            .run_with(self.worktree, args, &self.env, LOCAL_LIMIT)
            .await?;
        match done.code {
            Some(0) => Ok(done.stdout),
            _ => {
                let what = args.first().map(|a| a.to_string_lossy());
                Err(failure(format!(
                    "git {}: {}",
                    what.unwrap_or_default(),
                    done.stderr
                )))
            }
        }
    }

    async fn plain(&self, args: &[&str]) -> Result<Vec<u8>, ContractError> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.run(&args).await
    }

    async fn id(&self, args: &[&str]) -> Result<String, ContractError> {
        let text = self.plain(args).await?;
        let id = String::from_utf8_lossy(text.trim_ascii()).into_owned();
        is_commit(&id)
            .then_some(id)
            .ok_or_else(|| failure("git gave no identifier"))
    }
}

async fn open<'a>(
    git: &'a Git<'a>,
    data: &'a Path,
    worktree: &'a Path,
    name: Option<&'a str>,
) -> Result<Repository<'a>, ContractError> {
    let (Some(data), Some(tree)) = (data.to_str(), worktree.to_str()) else {
        return Err(failure("the path of the worktree is not UTF-8"));
    };
    let mut env = vec![("GIT_DIR", data), ("GIT_WORK_TREE", tree)];
    if let Some(name) = name {
        env.extend([("GIT_AUTHOR_NAME", name), ("GIT_COMMITTER_NAME", name)]);
    }
    let repository = Repository { git, worktree, env };
    // Git enters the folder of a submodule to see whether it changed.
    let index = repository.plain(&["ls-files", "--stage", "-z"]).await?;
    if index
        .split(|b| *b == 0)
        .any(|entry| entry.starts_with(SUBMODULE))
    {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "a project with submodules cannot isolate its agents in containers",
        ));
    }
    Ok(repository)
}

fn known_data(repo: &Path, worktree: &Path) -> Result<PathBuf, ContractError> {
    data_of(repo, worktree).ok_or_else(|| failure("the clone does not know this worktree"))
}

/// Whether the work of an agent in this worktree can be committed: asked before it starts.
pub async fn check(git: &Git<'_>, repo: &Path, worktree: &Path) -> Result<(), ContractError> {
    let data = known_data(repo, worktree)?;
    open(git, &data, worktree, None).await.map(drop)
}

/// Commit everything that changed, on the branch of the worktree. Nothing of the agent may run
/// any more in the worktree.
pub async fn everything(git: &Git<'_>, what: &Commit<'_>) -> Result<Committed, ContractError> {
    let data = known_data(what.repo, what.worktree)?;
    let repository = open(git, &data, what.worktree, what.name).await?;
    // The only names with a final slash are the folders that are repositories.
    let others = repository
        .plain(&["ls-files", "--others", "--exclude-standard", "-z"])
        .await?;
    let left_out: Vec<PathBuf> = others
        .split(|b| *b == 0)
        .filter_map(|name| name.strip_suffix(b"/"))
        .map(path_of)
        .collect();
    if left_out.len() > MAX_NESTED {
        return Err(failure(format!(
            "more than {MAX_NESTED} Git repositories in the worktree"
        )));
    }
    let excluded: Vec<OsString> = left_out
        .iter()
        .map(|path| {
            let mut spec = OsString::from(":(exclude,top,literal)");
            spec.push(path);
            spec
        })
        .collect();
    let mut add: Vec<&OsStr> = ["add", "--all", "--", "."].map(OsStr::new).to_vec();
    add.extend(excluded.iter().map(OsString::as_os_str));
    repository.run(&add).await?;

    let tree = repository.id(&["write-tree"]).await?;
    let head = ["rev-parse", "--verify", "--end-of-options", "HEAD^{commit}"];
    let head = repository.id(&head).await?;
    let before = ["rev-parse", "--verify", "--end-of-options", "HEAD^{tree}"];
    if repository.id(&before).await? == tree {
        return Ok(Committed {
            commit: None,
            left_out,
        });
    }
    let message = message(what.message);
    let commit = repository
        .id(&["commit-tree", &tree, "-p", &head, "-m", &message])
        .await?;
    // Only from the commit it was made on.
    repository
        .plain(&["update-ref", "-m", "commit: agent", "HEAD", &commit, &head])
        .await?;
    Ok(Committed {
        commit: Some(commit),
        left_out,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::machine::Machine;
    use std::process::Command;

    struct World {
        dir: tempfile::TempDir,
    }

    impl World {
        fn new() -> Self {
            let world = Self {
                dir: tempfile::tempdir().unwrap(),
            };
            fs::create_dir(world.repo()).unwrap();
            world.git(&world.repo(), &["init", "-q", "-b", "main"]);
            for (key, value) in [("user.name", "env"), ("user.email", "env@example.com")] {
                world.git(&world.repo(), &["config", key, value]);
            }
            fs::write(world.repo().join("kept"), "1").unwrap();
            fs::create_dir(world.repo().join("folder")).unwrap();
            fs::write(world.repo().join("folder/gone"), "1").unwrap();
            fs::write(world.repo().join(".gitignore"), "ignored\n").unwrap();
            world.git(&world.repo(), &["add", "-A"]);
            world.git(&world.repo(), &["commit", "-qm", "first"]);
            let tree = world.tree();
            let tree = tree.to_str().unwrap();
            world.git(
                &world.repo(),
                &["worktree", "add", "-q", "-b", "work", tree],
            );
            world
        }

        fn repo(&self) -> PathBuf {
            self.dir.path().join("repo")
        }

        fn tree(&self) -> PathBuf {
            self.dir.path().join("work tree")
        }

        fn git(&self, dir: &Path, args: &[&str]) -> String {
            let done = Command::new("git").current_dir(dir).args(args).output();
            let done = done.unwrap();
            assert!(done.status.success(), "{args:?}: {done:?}");
            String::from_utf8(done.stdout).unwrap()
        }

        fn commit(&self, message: &str) -> Result<Committed, ContractError> {
            let machine = Machine::current();
            let git = Git::new(&machine).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let (repo, worktree) = (self.repo(), self.tree());
            runtime.block_on(everything(
                &git,
                &Commit {
                    repo: &repo,
                    worktree: &worktree,
                    message,
                    name: Some("Jane via Spillway Agent (m)"),
                },
            ))
        }
    }

    #[test]
    fn what_changed_is_committed_on_the_branch_and_only_once() {
        let world = World::new();
        let tree = world.tree();
        fs::write(tree.join("kept"), "2").unwrap();
        fs::write(tree.join("new\nline"), "x").unwrap();
        fs::write(tree.join("--force"), "x").unwrap();
        fs::write(tree.join(":(top)x"), "x").unwrap();
        fs::write(tree.join("ignored"), "x").unwrap();
        // A folder replaced by a link that leads out of the worktree.
        fs::remove_dir_all(tree.join("folder")).unwrap();
        std::os::unix::fs::symlink("/etc", tree.join("folder")).unwrap();

        let done = world.commit("feat: a thing\n\nWhy.\u{1b}[31m").unwrap();
        let commit = done.commit.unwrap();
        assert_eq!(
            world.git(&world.repo(), &["rev-parse", "work"]).trim(),
            commit
        );
        let shown = ["show", "-s", "--format=%an|%cn|%ae|%B", "work"];
        let shown = world.git(&world.repo(), &shown);
        let who = "Jane via Spillway Agent (m)";
        assert!(
            shown.starts_with(&format!(
                "{who}|{who}|env@example.com|feat: a thing\n\nWhy."
            )),
            "{shown}"
        );
        assert!(!shown.contains('\u{1b}'));
        let files = world.git(
            &world.repo(),
            &["ls-tree", "-r", "-z", "--name-only", "work"],
        );
        let mut files: Vec<&str> = files.split_terminator('\0').collect();
        files.sort_unstable();
        assert_eq!(
            files,
            [
                "--force",
                ".gitignore",
                ":(top)x",
                "folder",
                "kept",
                "new\nline"
            ]
        );
        assert_eq!(
            world.git(&world.repo(), &["cat-file", "blob", "work:folder"]),
            "/etc"
        );
        assert_eq!(world.git(&tree, &["status", "--porcelain"]), "");
        assert_eq!(world.commit("again").unwrap().commit, None);
    }

    #[test]
    fn a_repository_left_by_the_agent_is_never_entered() {
        let world = World::new();
        let proof = world.dir.path().join("ran");
        // The last one is a folder that the project already has.
        for (name, with_commit) in [("lib", true), ("empty", false), ("folder", false)] {
            let nested = world.tree().join(name);
            fs::create_dir_all(&nested).unwrap();
            world.git(&nested, &["init", "-q"]);
            fs::write(nested.join("file"), "x").unwrap();
            if with_commit {
                world.git(&nested, &["add", "."]);
                let who = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
                world.git(&nested, &[&who[..], &["commit", "-qm", "x"]].concat());
            }
            let run = format!("touch '{}'", proof.display());
            world.git(&nested, &["config", "core.fsmonitor", &run]);
            world.git(&nested, &["config", "filter.x.clean", &run]);
            fs::write(nested.join(".gitattributes"), "* filter=x\n").unwrap();
        }
        fs::write(world.tree().join("kept"), "2").unwrap();
        let done = world.commit("fix: x").unwrap();
        assert!(done.commit.is_some());
        let mut left_out = done.left_out;
        left_out.sort();
        assert_eq!(left_out, [Path::new("empty"), Path::new("lib")]);
        let changed = ["diff", "--name-only", "main", "work"];
        assert_eq!(
            world.git(&world.repo(), &changed),
            "folder/.gitattributes\nfolder/file\nkept\n"
        );
        assert!(!proof.exists());
    }

    #[test]
    fn the_git_file_of_the_worktree_is_not_followed() {
        let world = World::new();
        let evil = world.dir.path().join("evil");
        fs::create_dir(&evil).unwrap();
        world.git(&evil, &["init", "-q"]);
        let link = format!("gitdir: {}\n", evil.join(".git").display());
        fs::write(world.tree().join(".git"), link).unwrap();
        fs::write(world.tree().join("kept"), "2").unwrap();
        let commit = world.commit("fix: x").unwrap().commit.unwrap();
        assert_eq!(
            world.git(&world.repo(), &["rev-parse", "work"]).trim(),
            commit
        );
    }

    #[test]
    fn hooks_do_not_run_and_submodules_are_refused() {
        let world = World::new();
        let proof = world.dir.path().join("ran");
        let hooks = world.repo().join(".git/hooks");
        fs::create_dir_all(&hooks).unwrap();
        for hook in [
            "pre-commit",
            "commit-msg",
            "post-commit",
            "reference-transaction",
        ] {
            let hook = hooks.join(hook);
            fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", proof.display())).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            fs::set_permissions(&hook, mode).unwrap();
        }
        fs::write(world.tree().join("kept"), "2").unwrap();
        world.commit("fix: x").unwrap();
        assert!(!proof.exists());

        let head = world.git(&world.repo(), &["rev-parse", "HEAD"]);
        let entry = format!("160000,{},sub", head.trim());
        world.git(
            &world.tree(),
            &["update-index", "--add", "--cacheinfo", &entry],
        );
        let refused = world.commit("fix: y").unwrap_err();
        assert!(refused.message.contains("submodules"), "{refused:?}");
    }

    #[test]
    fn a_message_is_never_empty_nor_endless() {
        assert_eq!(message(" \n\u{7}\n"), "chore: save the work of the agent");
        assert_eq!(message("a\r\n\nb  \n"), "a\n\nb");
        assert_eq!(message(&"x".repeat(9000)).len(), MAX_MESSAGE_CHARS);
    }
}
