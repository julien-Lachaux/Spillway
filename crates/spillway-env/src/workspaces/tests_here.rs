//! The declared tests on a workstation without a runner: in a container, on a checkout of their
//! own, one run at a time (`specs/spec-container-engine.md`, section 7.4).
//!
//! What they run was written by an agent. The container holds the committed files and nothing of
//! the workspace that Git does not know, no key and no other folder, and reaches what the
//! operator's list of domain names allows. A runner, once there is one, always comes first.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use spillway_common::envelope::ContractError;
use spillway_common::environment::Kind;
use spillway_engine::agent::{self, Agent, Purpose};
use spillway_engine::gateway::Gateway;
use spillway_engine::{ContainerEngine, ExitOutcome, ImageRef, LogQuery, ResourceLimits};
use spillway_project::definition::agent_settings;

use super::contained::{self, not_configured, Given};
use super::git::Git;
use super::project::{self, Project, Runs};
use super::store::{create_private_dir, write_atomically, Record};
use super::{declared, engine_error, internal, run_settings, tests_run, Context};
use crate::settings;

/// In the folder of the run: everything that goes with its end.
const FOLDER: &str = "here";
/// Held by the run that has its turn. A dot is in no slug.
const TURN: &str = "turn.lock";
const POLL: Duration = Duration::from_secs(1);
/// The limit of a runner.
const LIMIT: Duration = Duration::from_secs(3 * 3600);
const LOG_TAIL: u32 = 5000;

/// Whether this environment runs the tests itself. One that names a runner never does, even when
/// it cannot reach it.
pub fn applies(context: &Context<'_>) -> bool {
    context.settings.kind == Kind::Local
        && context.settings.get(settings::RUNNER).is_none()
        && tests_run::program(context.machine).is_none()
}

/// What a run needs, checked before anything starts.
pub struct Ready {
    image: ImageRef,
    gateway_image: ImageRef,
    list: String,
    resources: ResourceLimits,
    runs: Runs,
    dotenv: Option<String>,
}

pub async fn ready(
    context: &Context<'_>,
    engine: &dyn ContainerEngine,
    git: &Git<'_>,
    project: &Project,
    base_commit: &str,
) -> Result<Ready, ContractError> {
    let text = declared::definition_text(git, &project.repo, base_commit)
        .await?
        .unwrap_or_default();
    let runs = project::runs(&text)?;
    let agents = agent_settings(&text).ok();
    let image = runs
        .image
        .as_deref()
        .or_else(|| agents.as_ref()?.image())
        .ok_or_else(|| {
            not_configured(
                "no runner is attached to this workstation, and the project declares no image to \
                 run its tests in a container (runs.image)",
            )
        })?;
    let image = ImageRef::new(image).map_err(engine_error)?;
    let gateway_image = contained::gateway_image(&context.settings)?;
    contained::present(engine, [&image, &gateway_image]).await?;
    let template = run_settings::template(git, project, base_commit, &runs).await?;
    Ok(Ready {
        image,
        gateway_image,
        list: contained::list(context.machine, context.settings.kind)?,
        resources: contained::resources(&context.settings)?,
        dotenv: template.map(|t| t.content),
        runs,
    })
}

/// A run that has its turn, and its checkout.
pub struct Here<'a> {
    context: &'a Context<'a>,
    engine: Box<dyn ContainerEngine>,
    ready: Ready,
    project: String,
    slug: String,
    folder: PathBuf,
    repo: PathBuf,
    prepared: bool,
    /// Frees the turn when it closes.
    _turn: File,
}

/// How a command ended, as `runq-remote` would say it: its status, and whether it is its own.
pub type End = (Option<i32>, bool);

impl<'a> Here<'a> {
    /// Wait for the turn of this run, then check out `commit` in `dir`, the folder of the run.
    pub async fn prepare(
        context: &'a Context<'a>,
        record: &Record,
        base: &str,
        commit: &str,
        dir: &Path,
    ) -> Result<Self, ContractError> {
        let unwritten = |e: io::Error| internal(format!("cannot prepare the test run: {e}"));
        let turn = dir.parent().unwrap_or(dir).join(TURN);
        let turn = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(turn)
            .map_err(unwritten)?;
        // The supervisor does nothing else meanwhile.
        while turn.try_lock().is_err() {
            tokio::time::sleep(POLL).await;
        }
        let git = Git::new(context.machine)?;
        let project = project::resolve(&context.root, &record.project)?;
        let engine = context.engine_for_changes()?;
        let base_commit = declared::base_commit(&git, &project.repo, base).await?;
        let ready = ready(context, engine.as_ref(), &git, &project, &base_commit).await?;
        let folder = dir.join(FOLDER);
        wipe(&folder).map_err(unwritten)?;
        git.prune_worktrees(&project.repo).await?;
        create_private_dir(&folder).map_err(unwritten)?;
        create_private_dir(&folder.join("home")).map_err(unwritten)?;
        let here = Self {
            context,
            engine,
            ready,
            project: record.project.clone(),
            slug: record.slug.clone(),
            repo: project.repo.clone(),
            folder,
            prepared: false,
            _turn: turn,
        };
        let tree = here.tree();
        git.add_detached(&project.repo, &tree, commit).await?;
        if let Some(content) = &here.ready.dotenv {
            // Takes the place of what the commit has there, a link included: never through it.
            write_atomically(&tree.join(".env"), content.as_bytes(), 0o600).map_err(unwritten)?;
        }
        Ok(here)
    }

    pub fn tree(&self) -> PathBuf {
        self.folder.join("tree")
    }

    /// Run a declared command, after what the project says prepares its runs.
    pub async fn run(
        &mut self,
        argv: &[String],
        each: &mut dyn FnMut(&str),
    ) -> Result<End, String> {
        if !self.prepared && !self.ready.runs.prepare.is_empty() {
            let end = self.contained(&self.ready.runs.prepare, each).await?;
            if end != (Some(0), true) {
                return Ok(end);
            }
        }
        self.prepared = true;
        self.contained(argv, each).await
    }

    async fn contained(&self, argv: &[String], each: &mut dyn FnMut(&str)) -> Result<End, String> {
        each(&format!("spillway-env: in a container: {}", argv.join(" ")));
        let unwritten = |e: io::Error| format!("cannot write what the container reads: {e}");
        let engine = self.engine.as_ref();
        let workspace = contained::names(&self.slug)?;
        let given = Given::new(&self.folder).map_err(unwritten)?;
        // The gateway has a user of its own.
        let list = given
            .file("egress.toml", self.ready.list.as_bytes(), 0o644)
            .map_err(unwritten)?;
        let program = contained::copy_this_program(given.folder()).map_err(unwritten)?;
        let mut env: BTreeMap<String, String> = self.ready.runs.env.clone();
        env.insert("SPILLWAY_WORKSPACE_SLUG".into(), self.slug.clone());
        let plan = agent::plan(Agent {
            purpose: Purpose::Tests,
            workspace: &workspace,
            environment: self
                .context
                .settings
                .get(settings::ENV_NAME)
                .unwrap_or("local"),
            project: &self.project,
            worktree: &self.tree(),
            image: self.ready.image.clone(),
            argv: argv.to_vec(),
            env,
            inputs: &[],
            home: Some(&self.folder.join("home")),
            resources: self.ready.resources,
            gateway: Gateway {
                image: self.ready.gateway_image.clone(),
                program: &program,
                rules: &list,
            },
        })
        .map_err(|e| e.to_string())?;
        let id = agent::start(engine, Purpose::Tests, &workspace, &plan)
            .await
            .map_err(|e| e.to_string())?;
        let ended = engine.wait(&id, Some(LIMIT)).await;
        match engine.logs(&id, &LogQuery::tail(LOG_TAIL)).await {
            Ok(lines) => lines.iter().for_each(|line| each(&line.text)),
            Err(e) => each(&format!("spillway-env: the output is lost: {e}")),
        }
        contained::refusals(engine, Purpose::Tests, &workspace, each).await;
        // Whatever happened, nothing of it goes on.
        agent::remove(engine, Purpose::Tests, &workspace)
            .await
            .map_err(|e| format!("the container of the tests may still be there: {e}"))?;
        match ended.map_err(|e| e.to_string())? {
            ExitOutcome::Exited(code) => Ok((Some(code), true)),
            ExitOutcome::TimedOut => Ok((Some(124), false)),
            ExitOutcome::Killed => Ok((None, false)),
            ExitOutcome::OomKilled => Err("the tests went over the memory of their container \
                                           (SPILLWAY_AGENT_MEMORY)"
                .into()),
        }
    }

    /// Delete the checkout. What stays goes before the next run.
    pub async fn end(self) {
        let _ = wipe(&self.folder);
        if let Ok(git) = Git::new(self.context.machine) {
            let _ = git.prune_worktrees(&self.repo).await;
        }
    }
}

/// Remove what a run whose supervisor was ended leaves in `dir`, the folder of the run.
pub async fn forget(context: &Context<'_>, slug: &str, dir: &Path) -> Result<(), ContractError> {
    let folder = dir.join(FOLDER);
    if !folder.exists() {
        return Ok(());
    }
    let engine = context.engine_for_changes()?;
    let workspace = contained::names(slug).map_err(internal)?;
    agent::remove(engine.as_ref(), Purpose::Tests, &workspace)
        .await
        .map_err(engine_error)?;
    wipe(&folder).map_err(|e| internal(format!("cannot delete the checkout of the tests: {e}")))
}

/// Delete a folder that a container wrote: some tools leave folders nobody may write in.
fn wipe(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            open_folders(folder)?;
            fs::remove_dir_all(folder)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

fn open_folders(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // Of the entry itself: a link is never followed.
        if entry.file_type()?.is_dir() {
            open_folders(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn read_only_folders_go_and_links_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o500)).unwrap();
        let folder = dir.path().join("run");
        let cache = folder.join("home/cache");
        fs::create_dir_all(cache.join("module")).unwrap();
        symlink(&outside, folder.join("link")).unwrap();
        for closed in [&cache.join("module"), &cache] {
            fs::set_permissions(closed, fs::Permissions::from_mode(0o500)).unwrap();
        }
        open_folders(&folder).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&cache), mode(&outside)), (0o700, 0o500));
        wipe(&folder).unwrap();
        assert!(!folder.exists() && outside.exists());
        wipe(&folder).unwrap();
    }
}
