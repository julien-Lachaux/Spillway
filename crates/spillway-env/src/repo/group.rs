//! The `group.*` commands (`specs/spec-groups.md`): the description of a group and its shared
//! context, a repository cloned in `<group>/context`. Both are kept in the marker file of the
//! group, which agents can write: what is read there is checked again.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::group::{
    is_description, is_new_name, Group, GroupList, SavedGroup, SharedContext,
};
use spillway_common::repository::DeployKey;
use spillway_common::request::Request;

use super::files::{is_real_folder, private_folder, write_private};
use super::git::{Read, TRANSFER_LIMIT};
use super::layout::{self, GROUP_CONTEXT, GROUP_MARKER};
use super::url::Source;
use super::{clone_failed, failure, io_failure, last_fetch, text, Context};
use crate::command::{row, Answer};
use crate::machine::read_bounded;

const MAX_MARKER_BYTES: u64 = 16 * 1024;
const REMOTE_HEAD: &str = "refs/remotes/origin/HEAD";
/// The commit of the last synchronisation. It came from the remote, whatever the remote says now:
/// among the remote refs, it is not taken for local work once the history was rewritten there.
const SYNCED: &str = "refs/remotes/spillway/synced";

/// The marker file, as written.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated_at: Option<String>,
}

/// What the marker file says, once checked.
#[derive(Debug, Default, PartialEq)]
struct Marker {
    description: String,
    context: Option<Source>,
    updated_at: Option<String>,
}

impl Marker {
    /// The marker of `folder`, and whether something in it was refused.
    fn read(folder: &Path) -> (Self, bool) {
        let file = folder.join(GROUP_MARKER);
        let plain = fs::symlink_metadata(&file).is_ok_and(|m| m.is_file());
        let stored = plain
            .then(|| read_bounded(&file, MAX_MARKER_BYTES).ok())
            .flatten()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| toml::from_str::<Stored>(&text).ok());
        let Some(stored) = stored else {
            return (Self::default(), true);
        };
        let mut refused = false;
        let mut good = |fine: bool| {
            refused |= !fine;
            fine
        };
        let marker = Self {
            description: Some(stored.description)
                .filter(|d| good(is_description(d)))
                .unwrap_or_default(),
            context: stored.context.and_then(|url| {
                let source = Source::parse(&url).ok();
                good(source.is_some());
                source
            }),
            updated_at: stored.updated_at.and_then(|at| {
                let at = spillway_engine::Timestamp::parse(&at);
                good(at.is_some());
                at.map(|t| t.to_string())
            }),
        };
        (marker, refused)
    }

    fn write(&self, folder: &Path) -> Result<(), ContractError> {
        let stored = Stored {
            description: self.description.clone(),
            context: self.context.as_ref().map(Source::web_url),
            updated_at: self.updated_at.clone(),
        };
        let text = toml::to_string(&stored)
            .map_err(|_| failure("the description of the group cannot be written"))?;
        write_private(&folder.join(GROUP_MARKER), text.as_bytes()).map_err(io_failure)
    }
}

/// The shared context a workspace of `project` may mount: declared, cloned, and where the layout
/// puts it, not where a link would lead.
pub fn shared_context(root: &Path, project: &str) -> Option<PathBuf> {
    let (group, _) = project.split_once('/')?;
    let folder = root.join(group);
    let context = folder.join(GROUP_CONTEXT);
    let real = is_real_folder(&folder)
        && is_real_folder(&context)
        && is_real_folder(&context.join(".git"));
    (real && Marker::read(&folder).0.context.is_some()).then_some(context)
}

/// The repositories the groups of the environment use as a context.
fn contexts(root: &Path) -> impl Iterator<Item = Source> + '_ {
    layout::groups(root)
        .into_iter()
        .filter_map(|name| Marker::read(&root.join(name)).0.context)
}

fn dirty(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::WorktreeDirty, message)
}

pub(super) async fn run(context: &Context<'_>, request: &Request) -> Result<Answer, ContractError> {
    match request.command.as_str() {
        "group.list" => {
            let mut groups = Vec::new();
            for name in layout::groups(&context.root) {
                groups.push(context.describe_group(&name).await);
            }
            let text = groups.iter().map(line).collect();
            let json = json!(GroupList { groups });
            Ok(Answer::Other { json, text })
        }
        "group.set" => {
            let wanted = match request.args.get("context") {
                Some(Value::Null) => None,
                Some(Value::String(url)) => Some(Source::parse(url)?),
                _ => {
                    return Err(ContractError::invalid(
                        "`context` must be the URL of a repository, or null for none",
                    ))
                }
            };
            let (name, description) = (text(request, "name")?, text(request, "description")?);
            let saved = context.set_group(name, description.trim(), wanted).await?;
            let mut text = group_text(&saved.group);
            if let Some(key) = &saved.removed_key {
                text += &row("DELETE ON FORGE", key);
            }
            let json = json!(saved);
            Ok(Answer::Other { json, text })
        }
        "group.sync" => {
            let name = text(request, "name")?;
            let expected = Source::parse(text(request, "context")?)?;
            context.sync_group(name, &expected).await?;
            let group = context.describe_group(name).await;
            let text = group_text(&group);
            let json = json!(group);
            Ok(Answer::Other { json, text })
        }
        other => Err(ContractError::new(
            ErrorCode::Internal,
            format!("{other} has no implementation"),
        )),
    }
}

impl Context<'_> {
    async fn describe_group(&self, name: &str) -> Group {
        let folder = self.root.join(name);
        let (marker, refused) = Marker::read(&folder);
        if refused {
            crate::log(&format!(
                "warning: group {name}: its {GROUP_MARKER} file holds something that is not \
                 understood: set the group again"
            ));
        }
        let context = match marker.context {
            Some(source) => Some(self.describe_context(&folder, &source).await),
            None => None,
        };
        Group {
            name: name.into(),
            description: marker.description,
            context,
            projects: self
                .projects_of(name)
                .iter()
                .map(layout::Project::id)
                .collect(),
            updated_at: marker.updated_at,
        }
    }

    async fn describe_context(&self, folder: &Path, source: &Source) -> SharedContext {
        let clone = folder.join(GROUP_CONTEXT);
        let cloned = self.is_clone_of(&clone, source).await;
        let mut commit = None;
        if cloned {
            let head = ["rev-parse", "-q", "--verify", "HEAD"];
            commit = self.git.line(&clone, &head).await;
        }
        SharedContext {
            remote: format!("{}/{}", source.forge.name(), source.path),
            dir: clone.display().to_string(),
            cloned,
            commit,
            last_fetch: cloned.then(|| last_fetch(&clone)).flatten(),
            key: DeployKey {
                fingerprint: self.ssh.fingerprint(&source.alias()).await,
                access: None,
            },
        }
    }

    fn projects_of(&self, group: &str) -> Vec<layout::Project> {
        let mut all = layout::projects(&self.root);
        all.retain(|p| p.group.as_deref() == Some(group));
        all
    }

    async fn is_clone_of(&self, clone: &Path, source: &Source) -> bool {
        is_real_folder(clone)
            && self
                .origin(clone)
                .await
                .is_some_and(|origin| origin.same(source))
    }

    /// Whether a group of this environment uses the repository as its context.
    pub(super) fn is_context(&self, source: &Source) -> bool {
        contexts(&self.root).any(|used| used.same(source))
    }

    /// The folder of a group that is there, or may be made there.
    fn group_folder(&self, name: &str) -> Result<PathBuf, ContractError> {
        let folder = self.root.join(name);
        if fs::symlink_metadata(&folder).is_ok() && !is_real_folder(&folder) {
            return Err(failure(format!(
                "{} is not a folder (a symbolic link?): nothing is done through it",
                folder.display()
            )));
        }
        Ok(folder)
    }

    async fn set_group(
        &self,
        name: &str,
        description: &str,
        wanted: Option<Source>,
    ) -> Result<SavedGroup, ContractError> {
        let exists = layout::is_name(name) && layout::is_group(&self.root.join(name));
        if !exists && !is_new_name(name) {
            return Err(ContractError::invalid(
                "`name` must be lowercase letters, digits and '-', and start with a letter or a \
                 digit",
            ));
        }
        if !is_description(description) {
            return Err(ContractError::invalid(
                "`description` must be one line of at most 500 characters",
            ));
        }
        let folder = self.group_folder(name)?;
        if !exists && is_real_folder(&folder.join("repo")) {
            return Err(ContractError::invalid(format!(
                "'{name}' is already a project at the root; choose another group name"
            )));
        }
        let (current, refused) = match exists {
            true => Marker::read(&folder),
            false => (Marker::default(), true),
        };
        let kept = match (&current.context, &wanted) {
            (Some(old), Some(new)) => old.same(new),
            (None, None) => true,
            _ => false,
        };
        let mut removed_key = None;
        // The former context, when it goes.
        let former = current.context.as_ref().filter(|_| !kept);
        if let Some(former) = former {
            self.remove_context(name, &folder, former).await?;
            removed_key = self.ssh.fingerprint(&former.alias()).await;
        }
        let same = kept && current.description == description;
        if refused || !same || current.updated_at.is_none() {
            private_folder(&folder).map_err(io_failure)?;
            Marker {
                description: description.into(),
                context: wanted,
                updated_at: Some(now()),
            }
            .write(&folder)?;
        }
        if let Some(former) = former {
            // Read after the marker was written: this group does not count any more.
            if self.is_context(former) || self.cloned(former).await.is_some() {
                removed_key = None;
            } else {
                self.ssh.remove(&former.alias())?;
            }
        }
        Ok(SavedGroup {
            group: self.describe_group(name).await,
            removed_key,
        })
    }

    /// Delete the clone of the former context, which nothing may still need.
    async fn remove_context(
        &self,
        group: &str,
        folder: &Path,
        former: &Source,
    ) -> Result<(), ContractError> {
        let clone = folder.join(GROUP_CONTEXT);
        if fs::symlink_metadata(&clone).is_err() {
            return Ok(());
        }
        let mut used = Vec::new();
        for project in self.projects_of(group) {
            let worktrees = self
                .git
                .worktrees(&project.clone_folder(&self.root))
                .await?;
            let place = project.folder(&self.root);
            used.extend(layout::workspaces(self.machine, &place, &worktrees)?);
        }
        if !used.is_empty() {
            used.sort();
            return Err(ContractError::new(
                ErrorCode::RepoInUse,
                format!(
                    "workspaces of this group may mount its shared context, remove them first \
                     with workspace down: {}",
                    used.join(", ")
                ),
            )
            .detail("workspaces", used));
        }
        if !self.is_clone_of(&clone, former).await {
            return Err(dirty(format!(
                "{} is not the clone of the shared context: move it away first",
                clone.display()
            )));
        }
        self.check_context_saved(&clone).await?;
        fs::remove_dir_all(&clone).map_err(io_failure)
    }

    async fn check_context_saved(&self, clone: &Path) -> Result<(), ContractError> {
        let worktrees = self.git.worktrees(clone).await?;
        if worktrees.len() > 1 {
            return Err(dirty("the clone of the shared context has other worktrees"));
        }
        self.check_saved(clone, &worktrees).await
    }

    /// Clone the context, or bring it to the default branch of its remote. Agents can write the
    /// marker: only the repository the operator expects is fetched.
    async fn sync_group(&self, name: &str, expected: &Source) -> Result<(), ContractError> {
        if !layout::is_name(name) || !layout::is_group(&self.root.join(name)) {
            return Err(ContractError::invalid(
                "no group of that name on this environment (see group list)",
            ));
        }
        let folder = self.group_folder(name)?;
        let source = Marker::read(&folder)
            .0
            .context
            .ok_or_else(|| ContractError::invalid("this group has no shared context"))?;
        if !source.same(expected) {
            return Err(ContractError::invalid(
                "the shared context of this group is another repository than the one asked for: \
                 check it (see group list), then set the group again",
            ));
        }
        let clone = folder.join(GROUP_CONTEXT);
        let exists = fs::symlink_metadata(&clone).is_ok();
        // Every refusal comes before the first change.
        if exists {
            if !self.is_clone_of(&clone, &source).await {
                return Err(clone_failed(format!(
                    "{} is something else than the clone of the shared context: move it away first",
                    clone.display()
                )));
            }
            self.check_context_saved(&clone).await?;
        }
        self.ssh.check_owner(&source)?;
        let rejected = |why: &str| {
            ContractError::new(ErrorCode::DeployKeyRejected, why)
                .detail("forge", source.forge.host())
        };
        if !self.ssh.has_key(&source.alias()) {
            return Err(rejected(
                "there is no deploy key for this repository yet: run repo prepare and add the \
                 key on the forge",
            ));
        }
        self.ssh.configure(&source)?;
        let remote = source.remote_url();
        match self.git.read_access(&remote).await? {
            Read::Accepted => {}
            Read::Refused => {
                return Err(rejected(
                    "the forge refuses the deploy key: add it in the settings of the repository; \
                     read access is enough",
                ))
            }
            Read::Unknown => return Err(clone_failed("the forge cannot be reached")),
        }
        if exists {
            let set = ["remote", "set-url", "origin", &remote];
            self.git.output(&clone, &set).await?;
        } else {
            let target = clone
                .to_str()
                .ok_or_else(|| clone_failed("the group folder has an unusual name"))?;
            let args = ["clone", "--quiet", "--", &remote, target];
            let done = self.git.run(None, &args, TRANSFER_LIMIT).await;
            if !done.as_ref().is_ok_and(|d| d.code == Some(0)) {
                // A killed clone leaves its folder behind.
                let _ = fs::remove_dir_all(&clone);
                done?;
                return Err(clone_failed("git clone failed"));
            }
        }
        let fetch = ["fetch", "--quiet", "--prune", "origin"];
        let done = self.git.run(Some(&clone), &fetch, TRANSFER_LIMIT).await?;
        if done.code != Some(0) {
            return Err(clone_failed("git fetch failed"));
        }
        // The default branch may have changed. An empty repository has none.
        let set_head = ["remote", "set-head", "origin", "--auto"];
        let followed = self
            .git
            .run(Some(&clone), &set_head, TRANSFER_LIMIT)
            .await?;
        let verify = ["rev-parse", "-q", "--verify", REMOTE_HEAD];
        if self.git.line(&clone, &verify).await.is_none() {
            let any = ["for-each-ref", "--count=1", "refs/remotes/origin"];
            if self.git.line(&clone, &any).await.is_none() {
                return Ok(());
            }
            return Err(clone_failed("the repository has no default branch"));
        }
        if followed.code != Some(0) {
            return Err(clone_failed("the default branch cannot be read"));
        }
        // Everything here came from the remote, as checked above: nothing is lost, even when
        // the remote rewrote its history.
        let reset = ["reset", "--quiet", "--hard", REMOTE_HEAD];
        self.git.output(&clone, &reset).await?;
        let keep = ["update-ref", SYNCED, "HEAD"];
        self.git.output(&clone, &keep).await?;
        Ok(())
    }
}

fn now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .and_then(spillway_engine::Timestamp::from_unix);
    now.map(|t| t.to_string()).unwrap_or_default()
}

fn line(group: &Group) -> String {
    let context = group.context.as_ref().map_or("", |c| c.remote.as_str());
    row(&format!("{:<39}", group.name), context)
}

fn group_text(group: &Group) -> String {
    let mut text = [
        row("GROUP", &group.name),
        row("DESCRIPTION", &group.description),
        row("PROJECTS", &group.projects.join(", ")),
    ]
    .concat();
    let Some(context) = &group.context else {
        return text + &row("CONTEXT", "(none)");
    };
    text += &row("CONTEXT", &context.remote);
    text += &row("FOLDER", &context.dir);
    let state = match (&context.commit, context.cloned) {
        (Some(commit), true) => commit.as_str(),
        (None, true) => "(empty repository)",
        (_, false) => "(not cloned: run repo prepare, add the key, then group sync)",
    };
    text + &row("COMMIT", state)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn folder(text: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(GROUP_MARKER), text).unwrap();
        dir
    }

    #[test]
    fn a_marker_is_read_back_as_written() {
        let dir = folder("");
        assert_eq!(Marker::read(dir.path()), (Marker::default(), false));
        let marker = Marker {
            description: "Site \"public\" \\ API".into(),
            context: Some(Source::parse("git@gitlab.com:acme/sub/context.git").unwrap()),
            updated_at: Some(now()),
        };
        marker.write(dir.path()).unwrap();
        assert_eq!(Marker::read(dir.path()), (marker, false));
    }

    #[test]
    fn what_agents_wrote_in_a_marker_is_checked() {
        let good = "description = \"kept\"\n";
        for (text, description) in [
            ("not toml [".to_string(), ""),
            ("description = 3".into(), ""),
            ("description = \"a\\nb\"".into(), ""),
            (
                format!("{good}context = \"https://evil.example/a/b\""),
                "kept",
            ),
            (
                format!("{good}context = \"https://u:p@github.com/a/b\""),
                "kept",
            ),
            (format!("{good}updated_at = \"soon\""), "kept"),
            (format!("{good}#{}", "x".repeat(20_000)), ""),
        ] {
            let (marker, refused) = Marker::read(folder(&text).path());
            assert!(refused, "{text:.40}");
            assert_eq!((marker.context, marker.updated_at), (None, None));
            assert_eq!(marker.description, description, "{text:.40}");
        }
        // Not through a link.
        let real = folder(good);
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(GROUP_MARKER);
        std::os::unix::fs::symlink(real.path().join(GROUP_MARKER), link).unwrap();
        assert_eq!(Marker::read(dir.path()), (Marker::default(), true));
    }

    #[test]
    fn only_a_declared_and_cloned_context_is_lent_to_workspaces() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shop = root.join("shop");
        let marker = shop.join(GROUP_MARKER);
        let clone = shop.join("context");
        fs::create_dir_all(&shop).unwrap();
        fs::write(&marker, "context = \"https://github.com/acme/context\"").unwrap();
        assert_eq!(shared_context(root, "shop/front"), None);
        fs::create_dir_all(clone.join(".git")).unwrap();
        assert_eq!(shared_context(root, "shop/front"), Some(clone.clone()));
        assert_eq!(shared_context(root, "front"), None);
        fs::write(&marker, "").unwrap();
        assert_eq!(shared_context(root, "shop/front"), None);

        fs::write(&marker, "context = \"https://github.com/acme/context\"").unwrap();
        fs::rename(&clone, root.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), &clone).unwrap();
        assert_eq!(shared_context(root, "shop/front"), None);
    }
}
