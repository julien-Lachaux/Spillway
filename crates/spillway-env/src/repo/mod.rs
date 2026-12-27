//! The `repo.*` commands, and `group.*` in [`group`]: one deploy key per repository and environment, added on the forge by
//! hand. No call to a forge's API and no token.

pub mod files;
mod git;
pub(crate) mod group;
pub(crate) mod layout;
mod ssh;
pub mod url;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::repository::{
    Access, DeployKey, PreparedKey, RemovedRepository, Repository, RepositoryList,
};
use spillway_common::request::Request;
use spillway_engine::Timestamp;

use crate::command::{row, Answer};
use crate::linux;
use crate::machine::{read_bounded, Machine};
use crate::projects;
use crate::settings::Settings;
use crate::trust::Trusted;
use crate::workspaces::approval;

use files::{is_real_folder, private_folder};
use git::{Git, Read, TRANSFER_LIMIT};
use layout::Project;
use ssh::Ssh;
use url::Source;

/// Files of a repository read to describe it.
const MAX_PROJECT_FILE_BYTES: u64 = 1024 * 1024;

/// `forge/owner/repo` of a supported URL, for the call journal: a URL itself is not kept, and
/// one that carries a user or a token is not supported.
pub fn project_of(url: &str) -> Option<String> {
    let source = Source::parse(url).ok()?;
    Some(format!("{}/{}", source.forge.name(), source.path))
}

struct Context<'a> {
    machine: &'a Machine,
    settings: &'a Settings,
    trusted: Trusted,
    root: PathBuf,
    git: Git<'a>,
    ssh: Ssh<'a>,
}

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

fn clone_failed(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::CloneFailed, message)
}

fn io_failure(error: io::Error) -> ContractError {
    failure(format!("cannot change the project folders: {error}"))
}

pub async fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<Answer, ContractError> {
    let command = request.command.as_str();
    request.allow_args(match command {
        "repo.prepare" => &["url", "rotate"],
        "repo.clone" => &["url"],
        "repo.check" => &["project"],
        "repo.remove" => &["project", "force"],
        "repo.move" => &["project", "group"],
        "group.set" => &["name", "description", "context"],
        "group.sync" => &["name", "context"],
        _ => &[],
    })?;
    let context = Context {
        machine,
        settings,
        trusted: Trusted::load(machine, settings),
        root: layout::root(machine, settings)?,
        git: Git::new(machine)?,
        ssh: Ssh::new(machine)?,
    };
    // Held until the command ends.
    let _lock = match command {
        "repo.list" | "repo.check" | "group.list" => {
            if let Err(error) = layout::check_layout(machine, settings) {
                crate::log(&format!("warning: {error}"));
            }
            None
        }
        _ => {
            layout::check_layout(machine, settings)?;
            Some(layout::lock(machine)?)
        }
    };
    match command {
        "repo.prepare" => {
            let source = Source::parse(text(request, "url")?)?;
            let rotate = flag(request, "rotate")?;
            let key = context.prepare(&source, rotate).await?;
            Ok(prepared_answer(key, &source.deploy_key_page()))
        }
        "repo.clone" => {
            let source = Source::parse(text(request, "url")?)?;
            context.clone_repo(&source).await.map(repository_answer)
        }
        "repo.list" => {
            let mut repositories = Vec::new();
            for project in layout::projects(&context.root) {
                match context.source(&project).await {
                    Some(source) => {
                        repositories.push(context.describe(&project, &source, None).await);
                    }
                    None => crate::log(&format!(
                        "warning: {}: its origin is not a repository set up by spillway-env",
                        project.id()
                    )),
                }
            }
            Ok(list_answer(RepositoryList { repositories }))
        }
        "repo.check" => {
            let (project, source) = context.existing(text(request, "project")?).await?;
            context
                .check(&project, &source)
                .await
                .map(repository_answer)
        }
        "repo.remove" => {
            let (project, source) = context.existing(text(request, "project")?).await?;
            let force = flag(request, "force")?;
            let removed = context.remove(&project, &source, force).await?;
            // Another repository may take this name: it starts with nothing approved.
            approval::forget_project(machine, &project.id())?;
            Ok(Answer::Other {
                text: [
                    row("REMOVED", &removed.project),
                    row(
                        "DELETE ON FORGE",
                        removed.fingerprint.as_deref().unwrap_or("(no key)"),
                    ),
                ]
                .concat(),
                json: json!(removed),
            })
        }
        "repo.move" => {
            let (project, source) = context.existing(text(request, "project")?).await?;
            let group = match request.args.get("group") {
                Some(Value::Null) => None,
                Some(Value::String(group)) if layout::is_name(group) => Some(group.clone()),
                _ => {
                    return Err(ContractError::invalid(
                        "`group` must be a group name, or null for the root",
                    ))
                }
            };
            let moved = context.move_to(&project, group).await?;
            if moved != project {
                approval::forget_project(machine, &project.id())?;
            }
            Ok(repository_answer(
                context.describe(&moved, &source, None).await,
            ))
        }
        command if command.starts_with("group.") => group::run(&context, request).await,
        other => Err(ContractError::new(
            ErrorCode::Internal,
            format!("{other} has no implementation"),
        )),
    }
}

fn text<'r>(request: &'r Request, name: &str) -> Result<&'r str, ContractError> {
    request
        .args
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ContractError::invalid(format!("`{name}` must be given, as a string")))
}

fn flag(request: &Request, name: &str) -> Result<bool, ContractError> {
    match request.args.get(name) {
        None => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(ContractError::invalid(format!(
            "`{name}` must be true or false"
        ))),
    }
}

impl Context<'_> {
    /// The repository a clone comes from, read from its origin.
    async fn source(&self, project: &Project) -> Option<Source> {
        self.origin(&project.clone_folder(&self.root)).await
    }

    async fn origin(&self, clone: &Path) -> Option<Source> {
        // Without its own `.git`, Git would answer for a repository above.
        if !is_real_folder(&clone.join(".git")) {
            return None;
        }
        // The stored value: `remote get-url` would apply the rewrites of the configuration.
        let url = self
            .git
            .line(clone, &["config", "--local", "--get", "remote.origin.url"])
            .await?;
        Source::from_remote_url(&url)
    }

    async fn existing(&self, reference: &str) -> Result<(Project, Source), ContractError> {
        let project = layout::find(&self.root, reference)?;
        project.check_folders(&self.root)?;
        let source = self.source(&project).await.ok_or_else(|| {
            ContractError::new(
                ErrorCode::UnknownRepo,
                "the origin of this project is not a repository set up by spillway-env",
            )
        })?;
        Ok((project, source))
    }

    /// Where the repository is already cloned, and as which.
    async fn cloned(&self, source: &Source) -> Option<(Project, Source)> {
        for project in layout::projects(&self.root) {
            if let Some(origin) = self.source(&project).await.filter(|s| s.same(source)) {
                return Some((project, origin));
            }
        }
        None
    }

    async fn prepare(&self, source: &Source, rotate: bool) -> Result<PreparedKey, ContractError> {
        let alias = source.alias();
        let title = format!(
            "spillway-agent@{}",
            linux::host_name(self.machine)
                .as_deref()
                .unwrap_or("environment")
        );
        self.ssh.check_owner(source)?;
        self.ssh.configure(source)?;
        let mut old_fingerprint = None;
        if rotate || !self.ssh.has_key(&alias) {
            if rotate {
                old_fingerprint = self.ssh.fingerprint(&alias).await;
            }
            self.ssh.create_key(source, &title).await?;
        }
        let (Some(public_key), Some(fingerprint)) = (
            self.ssh.public_key(&alias),
            self.ssh.fingerprint(&alias).await,
        ) else {
            return Err(failure(format!(
                "the public key of {alias} cannot be read: run repo prepare with rotate"
            )));
        };
        let project = match self.cloned(source).await {
            Some((project, _)) => project.id(),
            None => source.project().to_string(),
        };
        let read = self.git.read_access(&source.remote_url()).await? == Read::Accepted;
        Ok(PreparedKey {
            project,
            public_key,
            fingerprint,
            key_title: title,
            read,
            old_fingerprint,
        })
    }

    async fn clone_repo(&self, source: &Source) -> Result<Repository, ContractError> {
        let rejected = |why: &str| {
            ContractError::new(ErrorCode::DeployKeyRejected, why)
                .detail("forge", source.forge.host())
        };
        let existing = self.cloned(source).await;
        // A clone keeps its spelling: the forges ignore case, the URL given may differ.
        let (project, source) = match &existing {
            Some((project, origin)) => (project.clone(), origin),
            None => (
                Project {
                    group: None,
                    name: source.project().into(),
                },
                source,
            ),
        };
        // Every refusal comes before the first change.
        project.check_folders(&self.root)?;
        let clone = project.clone_folder(&self.root);
        if existing.is_none() {
            if !layout::is_name(&project.name) {
                return Err(clone_failed("this repository name cannot be a folder name"));
            }
            project.check_names(&self.root).map_err(clone_failed)?;
            if fs::symlink_metadata(&clone).is_ok() {
                return Err(clone_failed(format!(
                    "a different repository already lives at {}: move it into a group first \
                     (repo move)",
                    clone.display()
                )));
            }
        }
        self.ssh.check_owner(source)?;
        if !self.ssh.has_key(&source.alias()) {
            return Err(rejected(
                "there is no deploy key for this repository yet: run repo prepare and add the \
                 key on the forge",
            ));
        }
        self.ssh.configure(source)?;
        let remote = source.remote_url();
        match self.git.read_access(&remote).await? {
            Read::Accepted => {}
            Read::Refused => {
                return Err(rejected(
                    "the forge refuses the deploy key: add it in the settings of the repository, \
                     with write access",
                ))
            }
            Read::Unknown => return Err(clone_failed("the forge cannot be reached")),
        }
        if existing.is_some() {
            let set = ["remote", "set-url", "origin", &remote];
            self.git.output(&clone, &set).await?;
        } else {
            self.first_clone(&project, &remote).await?;
        }
        let fetch = ["fetch", "--quiet", "origin"];
        let done = self.git.run(Some(&clone), &fetch, TRANSFER_LIMIT).await?;
        if done.code != Some(0) {
            return Err(clone_failed("git fetch failed"));
        }
        for folder in ["worktrees", "briefs"] {
            private_folder(&project.folder(&self.root).join(folder)).map_err(io_failure)?;
        }
        let access = Access {
            read: Some(true),
            write: self.git.write_access(&clone).await?,
        };
        Ok(self.describe(&project, source, Some(access)).await)
    }

    async fn first_clone(&self, project: &Project, remote: &str) -> Result<(), ContractError> {
        let folder = project.folder(&self.root);
        let made = !folder.exists();
        private_folder(&folder).map_err(io_failure)?;
        let clone = project.clone_folder(&self.root);
        let target = clone
            .to_str()
            .ok_or_else(|| clone_failed("the project folder has an unusual name"))?;
        let args = ["clone", "--quiet", "--", remote, target];
        let done = self.git.run(None, &args, TRANSFER_LIMIT).await;
        if done.as_ref().is_ok_and(|d| d.code == Some(0)) {
            return Ok(());
        }
        // A killed clone leaves its folder behind.
        let _ = fs::remove_dir_all(&clone);
        if made {
            let _ = fs::remove_dir(&folder);
        }
        done?;
        Err(clone_failed("git clone failed"))
    }

    async fn check(&self, project: &Project, source: &Source) -> Result<Repository, ContractError> {
        let read = self.git.read_access(&source.remote_url()).await?;
        let access = Access {
            read: match read {
                Read::Accepted => Some(true),
                Read::Refused => Some(false),
                Read::Unknown => None,
            },
            write: match read {
                Read::Accepted => {
                    self.git
                        .write_access(&project.clone_folder(&self.root))
                        .await?
                }
                _ => None,
            },
        };
        Ok(self.describe(project, source, Some(access)).await)
    }

    async fn describe(
        &self,
        project: &Project,
        source: &Source,
        access: Option<Access>,
    ) -> Repository {
        let clone = project.clone_folder(&self.root);
        let head = [
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ];
        Repository {
            project: project.id(),
            forge: source.forge.host().into(),
            dir: clone.display().to_string(),
            remote: format!("{}/{}", source.forge.name(), source.path),
            default_branch: self
                .git
                .line(&clone, &head)
                .await
                .and_then(|b| b.strip_prefix("origin/").map(Into::into)),
            key: DeployKey {
                fingerprint: self.ssh.fingerprint(&source.alias()).await,
                access,
            },
            has_up_command: has_up_command(&clone),
            min_version: min_version(&clone),
            last_fetch: last_fetch(&clone),
            isolation_required: Some(projects::isolation_required(
                self.settings,
                &self.trusted,
                &self.root,
                url::identity(&source.web_url()).as_deref(),
            )),
        }
    }

    /// Refused while the project has workspaces: their paths and containers depend on it.
    fn check_unused(&self, project: &Project, worktrees: &[PathBuf]) -> Result<(), ContractError> {
        let used = layout::workspaces(self.machine, &project.folder(&self.root), worktrees)?;
        if used.is_empty() {
            return Ok(());
        }
        Err(ContractError::new(
            ErrorCode::RepoInUse,
            format!(
                "the project has workspaces, remove them first with workspace down: {}",
                used.join(", ")
            ),
        )
        .detail("workspaces", used))
    }

    /// The clone is the only place that keeps uncommitted and unpushed work.
    async fn check_saved(&self, clone: &Path, worktrees: &[PathBuf]) -> Result<(), ContractError> {
        let refuse = |why: String| Err(ContractError::new(ErrorCode::WorktreeDirty, why));
        for worktree in worktrees {
            // A folder removed by hand holds nothing any more.
            if fs::symlink_metadata(worktree).is_err() {
                continue;
            }
            if self.git.is_dirty(worktree).await? {
                return refuse(format!("uncommitted changes in {}", worktree.display()));
            }
            // A detached HEAD is on no branch.
            let head = ["rev-list", "--count", "HEAD", "--not", "--remotes"];
            if self
                .git
                .line(worktree, &head)
                .await
                .is_some_and(|n| n != "0")
            {
                return refuse(format!(
                    "commits missing from the remote in {}",
                    worktree.display()
                ));
            }
        }
        let branches = ["rev-list", "--count", "--branches", "--not", "--remotes"];
        if self.git.output(clone, &branches).await?.trim() != "0" {
            return refuse("local branches have commits missing from the remote".into());
        }
        let stash = ["rev-parse", "-q", "--verify", "refs/stash"];
        if self.git.line(clone, &stash).await.is_some() {
            return refuse("the clone holds stashed changes".into());
        }
        Ok(())
    }

    async fn remove(
        &self,
        project: &Project,
        source: &Source,
        force: bool,
    ) -> Result<RemovedRepository, ContractError> {
        let clone = project.clone_folder(&self.root);
        if !is_real_folder(&clone.join(".git")) {
            return Err(failure(format!("{} is not a plain clone", clone.display())));
        }
        let worktrees = self.git.worktrees(&clone).await?;
        self.check_unused(project, &worktrees)?;
        if !force {
            self.check_saved(&clone, &worktrees).await?;
        }
        let fingerprint = self.ssh.fingerprint(&source.alias()).await;
        // Git removes a worktree only if it is one of this clone, wherever it is.
        for worktree in worktrees.iter().skip(1) {
            if fs::symlink_metadata(worktree).is_err() {
                continue;
            }
            let path = worktree
                .to_str()
                .ok_or_else(|| failure("a worktree has an unusual name"))?;
            let remove = ["worktree", "remove", "--force", "--", path];
            self.git.output(&clone, &remove).await?;
        }
        let folder = project.folder(&self.root);
        fs::remove_dir_all(&clone).map_err(io_failure)?;
        // Documents about the project stay: the folders go only when they are empty.
        for empty in [folder.join("worktrees"), folder.join("briefs"), folder] {
            let _ = fs::remove_dir(empty);
        }
        // `repo-add --group` could clone one repository twice: the other clone keeps the key.
        // So does a group that has it as its shared context.
        if self.cloned(source).await.is_none() && !self.is_context(source) {
            self.ssh.remove(&source.alias())?;
        }
        Ok(RemovedRepository {
            project: project.id(),
            fingerprint,
        })
    }

    /// Moves the whole project folder; the key and the SSH alias do not change.
    async fn move_to(
        &self,
        project: &Project,
        group: Option<String>,
    ) -> Result<Project, ContractError> {
        let target = Project {
            group,
            name: project.name.clone(),
        };
        if target == *project {
            return Ok(target);
        }
        let (from, to) = (project.folder(&self.root), target.folder(&self.root));
        let clone = project.clone_folder(&self.root);
        let worktrees = self.git.worktrees(&clone).await?;
        self.check_unused(project, &worktrees)?;
        target.check_folders(&self.root)?;
        target
            .check_names(&self.root)
            .map_err(ContractError::invalid)?;
        if fs::symlink_metadata(&to).is_ok() {
            return Err(ContractError::invalid(format!(
                "{} already exists",
                to.display()
            )));
        }
        if let Some(group) = &target.group {
            let folder = self.root.join(group);
            private_folder(&folder).map_err(io_failure)?;
            let marker = folder.join(layout::GROUP_MARKER);
            if !marker.is_file() {
                files::write_private(&marker, b"").map_err(io_failure)?;
            }
        }
        fs::rename(&from, &to).map_err(io_failure)?;
        // Where each linked worktree is now.
        let linked: Vec<String> = worktrees
            .iter()
            .skip(1)
            .map(|path| match path.strip_prefix(&from) {
                Ok(inside) => to.join(inside),
                Err(_) => path.clone(),
            })
            .filter(|path| path.is_dir())
            .filter_map(|path| path.into_os_string().into_string().ok())
            .collect();
        if !linked.is_empty() {
            let mut args = vec!["worktree", "repair", "--"];
            args.extend(linked.iter().map(String::as_str));
            let repaired = self
                .git
                .output(&target.clone_folder(&self.root), &args)
                .await;
            if let Err(error) = repaired {
                // Back to the paths Git still knows.
                fs::rename(&to, &from).map_err(io_failure)?;
                return Err(error);
            }
        }
        Ok(target)
    }
}

/// A file of the repository. A link that leaves the clone is not followed.
fn project_file(clone: &Path, relative: &str) -> Option<toml::Table> {
    let file = fs::canonicalize(clone.join(relative)).ok()?;
    if !file.starts_with(fs::canonicalize(clone).ok()?) {
        return None;
    }
    let bytes = read_bounded(&file, MAX_PROJECT_FILE_BYTES).ok()?;
    std::str::from_utf8(&bytes).ok()?.parse().ok()
}

/// The definition declares a `workspace.up` argument list.
fn has_up_command(clone: &Path) -> bool {
    project_file(clone, ".spillway/project.toml").is_some_and(|definition| {
        definition
            .get("workspace")
            .and_then(|w| w.get("up"))
            .and_then(toml::Value::as_array)
            .is_some_and(|argv| !argv.is_empty() && argv.iter().all(toml::Value::is_str))
    })
}

fn min_version(clone: &Path) -> Option<String> {
    let lock = project_file(clone, ".spillway/lock.toml")?;
    let version = semver::Version::parse(lock.get("version")?.as_str()?).ok()?;
    Some(version.to_string()).filter(|v| v.len() <= 64)
}

fn last_fetch(clone: &Path) -> Option<String> {
    let modified = fs::metadata(clone.join(".git/FETCH_HEAD"))
        .ok()?
        .modified()
        .ok()?;
    let seconds = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(Timestamp::from_unix(i64::try_from(seconds).ok()?)?.to_string())
}

fn prepared_answer(key: PreparedKey, page: &str) -> Answer {
    let mut text = [
        row("PROJECT", &key.project),
        row("KEY TITLE", &key.key_title),
        row("FINGERPRINT", &key.fingerprint),
    ]
    .concat();
    if let Some(old) = &key.old_fingerprint {
        text += &row("DELETE ON FORGE", old);
    }
    // Printed whole, to be copied: it was checked to hold no control character.
    text += &format!("PUBLIC KEY\n{}\n", key.public_key);
    text += if key.read {
        "The forge already accepts this key.\n"
    } else {
        "Add it as a deploy key, with write access, on the page below, then run repo clone.\n"
    };
    if !key.read {
        text += &format!("{page}\n");
    }
    Answer::Other {
        text,
        json: json!(key),
    }
}

fn access_text(access: Option<bool>) -> &'static str {
    match access {
        Some(true) => "OK",
        Some(false) => "REFUSED",
        None => "(not tested)",
    }
}

fn repository_answer(repository: Repository) -> Answer {
    let mut text = [
        row("PROJECT", &repository.project),
        row("REMOTE", &repository.remote),
        row("FOLDER", &repository.dir),
        row(
            "DEFAULT BRANCH",
            repository.default_branch.as_deref().unwrap_or("(unknown)"),
        ),
        row(
            "FINGERPRINT",
            repository.key.fingerprint.as_deref().unwrap_or("(no key)"),
        ),
    ]
    .concat();
    if let Some(access) = repository.key.access {
        text += &row("READ ACCESS", access_text(access.read));
        text += &row("WRITE ACCESS", access_text(access.write));
    }
    Answer::Other {
        text,
        json: json!(repository),
    }
}

fn list_answer(list: RepositoryList) -> Answer {
    Answer::Other {
        text: list
            .repositories
            .iter()
            .map(|r| row(&format!("{:<39}", r.project), &r.remote))
            .collect(),
        json: json!(list),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_repository_declares_is_read_inside_it_only() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().join("repo");
        let spillway = clone.join(".spillway");
        fs::create_dir_all(&spillway).unwrap();
        assert!(!has_up_command(&clone));
        assert_eq!(min_version(&clone), None);
        let definition = spillway.join("project.toml");
        for (text, up) in [
            ("[workspace]\nup = [\"./up\"]", true),
            ("[workspace]\nup = []", false),
            ("[workspace]\nup = \"to-be-decided\"", false),
            ("not toml [", false),
        ] {
            fs::write(&definition, text).unwrap();
            assert_eq!(has_up_command(&clone), up, "{text}");
        }
        fs::write(spillway.join("lock.toml"), "version = \"0.4.0\"").unwrap();
        assert_eq!(min_version(&clone).as_deref(), Some("0.4.0"));
        fs::write(spillway.join("lock.toml"), "version = \"$(id)\"").unwrap();
        assert_eq!(min_version(&clone), None);

        #[cfg(unix)]
        {
            let outside = dir.path().join("outside.toml");
            fs::write(&outside, "version = \"9.9.9\"").unwrap();
            fs::remove_file(spillway.join("lock.toml")).unwrap();
            std::os::unix::fs::symlink(&outside, spillway.join("lock.toml")).unwrap();
            assert_eq!(min_version(&clone), None);
        }
    }
}
