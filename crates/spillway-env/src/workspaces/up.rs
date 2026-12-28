//! `workspace.up`: slug, limit, worktree, the project's command, posture audit, route, wait.
//!
//! The environment lock covers the limit and the slug; the workspace lock covers the rest. The
//! state is stored at every step, so that a caller that lost its connection can read it.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use spillway_common::contract::{suffixed_workspace_slug, workspace_slug};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;
use spillway_common::workspace::{ApplicableLimits, LimitWarning, StartStep, WorkspaceState};
use spillway_engine::application::FRONT_PORT;
use spillway_engine::posture::{self, Excess, MountRules};
use spillway_engine::workspace::{self, AuditReport};
use spillway_engine::{
    clean_text, AddedCapability, DeclaredLimits, Labels, NetworkName, NetworkSpec, ObjectKind,
    ResourceLimits, Timestamp,
};

use super::agent;
use super::approval::{self, Hook};
use super::exec::{self, Spec};
use super::git::Git;
use super::project::{self, Definition, Project};
use super::store::{canonical, create_private_dir, Record};
use super::{
    application, engine_error, env_file, internal, read, route, run_settings, runtime, Context,
    Output,
};
use crate::machine::{Machine, SEARCH_PATH};
use crate::repo;
use crate::settings;

/// Where a project's own web container listens.
const WEB_PORT: u16 = 80;
/// Time between a container being asked to stop and being killed.
const STOP_GRACE: Duration = Duration::from_secs(10);
/// Time the URL has to answer.
const URL_WAIT: Duration = Duration::from_secs(600);
const URL_RETRY: Duration = Duration::from_secs(5);
const TRUST_LIMIT: Duration = Duration::from_secs(30);
/// Lines of a failed command kept for `workspace.logs`.
const KEPT_LINES: usize = 200;
const KEPT_LINE_CHARS: usize = 1000;
/// Output events of one command; its end is kept in any case.
const MAX_OUTPUT_EVENTS: usize = 10_000;

pub struct Input<'a> {
    pub repo: &'a str,
    pub branch: &'a str,
    pub base: Option<&'a str>,
    pub actor: String,
}

pub async fn run(context: &Context<'_>, input: &Input<'_>) -> Result<Output, ContractError> {
    let settings = &context.settings;
    if !settings.missing(&[settings::DEV_DOMAIN]).is_empty() {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            format!("{} is not set on this environment", settings::DEV_DOMAIN),
        ));
    }
    // Until the worktree exists, so that the project is not removed or moved meanwhile.
    let repositories = context.store.lock_repositories()?;
    let project = project::resolve(&context.root, input.repo)?;
    let git = Git::new(context.machine)?;
    git.check_branch(&project.repo, input.branch).await?;

    let (mut record, before, _lock) = reserve(context, &project, input)?;
    let new = before.is_none();
    let made = ensure_worktree(context, &git, &project, input, &record, new).await;
    let declaration = match made {
        Ok(()) => run_settings::name_on_runner(context, &git, &project).await,
        Err(_) => None,
    };
    drop(repositories);
    if let Some(declaration) = declaration {
        run_settings::declare(context, &project.repo, &declaration).await;
    }
    let result = match made {
        Ok(()) => match start(context, &mut record).await {
            Err(error) => Err(name_kept(context, &record.slug, error).await),
            ok => ok,
        },
        // Nothing of ours was made: do not keep a slot for it.
        Err(error) if new => {
            context.store.delete(&record.slug)?;
            return Err(error);
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => {
            record.state = WorkspaceState::Running;
            record.step = None;
            record.error = None;
            record.hook_output.clear();
            context.store.save(&record)?;
            let engine = context.engine_for_changes()?;
            let shown = read::show_record(context, engine.as_ref(), record).await?;
            Ok(Output::Workspace(Box::new(shown)))
        }
        Err(error) => {
            match before {
                // Nothing was touched: the workspace is as the agent found it.
                Some(before) if error.code == ErrorCode::Busy => context.store.save(&before)?,
                _ => {
                    record.fail(&error);
                    context.store.save(&record)?;
                }
            }
            Err(error.detail("slug", record.slug))
        }
    }
}

/// The project of a workspace whose worktree is at its place, not a link to another folder, and
/// known to the clone: Git run in any other folder would answer for a repository above it. The
/// worktree must not pin a newer Spillway than this one. For what works on the project; clean-up
/// does not go through here.
pub(super) async fn present_worktree(
    context: &Context<'_>,
    record: &Record,
) -> Result<Project, ContractError> {
    let project = project::resolve(&context.root, &record.project)?;
    let worktree = &record.worktree;
    if *worktree == project.worktrees().join(&record.slug)
        && worktree.is_dir()
        && !worktree.is_symlink()
    {
        let here = canonical(worktree);
        let registered = Git::new(context.machine)?.worktrees(&project.repo).await?;
        if registered.iter().any(|w| canonical(&w.path) == here) {
            project::check_version(worktree, spillway_common::version())?;
            return Ok(project);
        }
    }
    Err(ContractError::new(
        ErrorCode::UnknownWorktree,
        "the worktree of this workspace is not at its place",
    )
    .detail("slug", record.slug.as_str()))
}

/// `name (why)` of each container that bears the workspace's name and that `down` leaves. Empty
/// when the engine cannot tell: this only adds to a report.
pub(super) async fn kept_containers(context: &Context<'_>, slug: &str) -> Vec<String> {
    let Ok(engine) = context.engine() else {
        return Vec::new();
    };
    let Ok(scope) = context
        .store
        .load_all()
        .map_err(|_| ())
        .and_then(|stored| context.scope(slug, &stored).map_err(|_| ()))
    else {
        return Vec::new();
    };
    workspace::kept(engine.as_ref(), &scope)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(name, why)| format!("container {} ({why})", name.as_str()))
        .collect()
}

/// A failed `up` also names the containers that may be in its way.
async fn name_kept(context: &Context<'_>, slug: &str, mut error: ContractError) -> ContractError {
    if !matches!(
        error.code,
        ErrorCode::HookFailed | ErrorCode::PostureViolation
    ) {
        return error;
    }
    let kept = kept_containers(context, slug).await;
    if !kept.is_empty() {
        error.message = format!(
            "{}; `down` does not remove {}: if left over, remove it with the container engine, \
             then run up again",
            error.message,
            kept.join(", ")
        );
        error = error.detail("containers_kept", kept);
    }
    error
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn now() -> Result<String, ContractError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| Timestamp::from_unix(i64::try_from(d.as_secs()).ok()?))
        .map(|t| t.to_string())
        .ok_or_else(|| internal("the clock of the environment is wrong"))
}

/// Under the environment lock: find the workspace of this branch, or reserve a slug within the
/// limit. Returns it in `starting`, as it was before when it existed, and its own lock, held.
fn reserve(
    context: &Context<'_>,
    project: &Project,
    input: &Input<'_>,
) -> Result<(Record, Option<Record>, super::store::Lock), ContractError> {
    let _environment = context.store.lock_environment()?;
    let stored = context.store.load_all()?;
    let existing = stored
        .records
        .iter()
        .find(|r| r.project == project.id && r.branch == input.branch);
    if let Some(found) = existing {
        let lock = context.store.lock_workspace(&found.slug)?;
        let before = context.store.load(&found.slug)?;
        let mut record = before.clone();
        record.state = WorkspaceState::Starting;
        record.step = Some(StartStep::Worktree);
        record.error = None;
        context.store.save(&record)?;
        return Ok((record, Some(before), lock));
    }
    // A workspace with the slug `<slug>-web` would own `ws-<slug>-web`, the web container of
    // `<slug>`, which would then be left out of the audit and the cleanup of `<slug>`.
    let taken = |slug: &str| {
        stored
            .slugs()
            .any(|s| s == slug || s == format!("{slug}-web") || slug == format!("{s}-web"))
    };
    let mut slug = workspace_slug(&project.name, &project.id, input.branch);
    if taken(&slug) {
        slug = suffixed_workspace_slug(&project.name, &project.id, input.branch);
    }
    if taken(&slug) {
        return Err(internal("no free slug for this branch"));
    }
    let max = context.settings.count(settings::MAX_WORKSPACES);
    if stored.count() >= max as usize {
        return Err(ContractError::new(
            ErrorCode::LimitReached,
            format!("{max} workspaces at most on this environment: remove one first"),
        )
        .detail("max_workspaces", max)
        .detail("workspaces", stored.count()));
    }
    let lock = context.store.lock_workspace(&slug)?;
    let worktree = project.worktrees().join(&slug);
    let mut record = Record::new(&slug, &project.id, input.branch, worktree);
    record.created_at = now()?;
    record.created_by = input.actor.clone();
    record.step = Some(StartStep::Worktree);
    context.store.save(&record)?;
    Ok((record, None, lock))
}

/// What starts the application of the workspace.
#[derive(PartialEq)]
enum How {
    Nothing,
    /// `workspace.up`, on the environment.
    Command(Vec<String>),
    /// `workspace.containers`, for an isolated project.
    Containers,
}

/// Everything once the worktree is there.
async fn start(context: &Context<'_>, record: &mut Record) -> Result<(), ContractError> {
    trust(context, &record.worktree).await;
    project::check_version(&record.worktree, spillway_common::version())?;
    let definition = project::definition(&record.worktree)?;
    let application = !definition.containers.is_empty();
    let isolation = match application || definition.up.is_some() {
        true => agent::isolation(context, record).await?.map(|i| i.mode),
        false => None,
    };
    let isolated = isolation.is_some();
    let how = match (&definition.up, isolation) {
        (_, Some(_)) if application => How::Containers,
        (Some(_), Some(mode)) => {
            return Err(ContractError::new(
                ErrorCode::NotConfigured,
                format!(
                    "the project isolates its agents (agents.isolation = \"{}\"): what they \
                     write does not run on the environment, so its workspace.up command is not \
                     run; declare the application in workspace.containers",
                    mode.name()
                ),
            ))
        }
        (Some(argv), None) => How::Command(argv.clone()),
        (None, _) => How::Nothing,
    };
    // Replacing the containers of the workspace would take the agent's away.
    let earlier = how != How::Containers && application::was_started(context, &record.slug);
    if (how == How::Containers || earlier) && agent::is_busy(context, &record.slug).await? {
        return Err(ContractError::new(
            ErrorCode::Busy,
            "an agent is at work in this workspace: its containers are not replaced meanwhile",
        ));
    }
    if earlier {
        context
            .events
            .step("containers", "removing the containers of an earlier up");
        let engine = context.engine_for_changes()?;
        application::remove(context, engine.as_ref(), &record.slug).await?;
    }
    if how == How::Nothing {
        // An earlier definition may have had an application.
        context
            .routes
            .remove(&record.slug)
            .map_err(|e| runtime(format!("cannot remove the route: {e}")))?;
        record.url = None;
        record.warnings.clear();
        record.limits = None;
        // Its tools run in the worktree all the same.
        return env_file::prepare(context, record, &definition).await;
    }

    let remote = context.settings.kind == Kind::Remote;
    let domain = match context.settings.get(settings::DEV_DOMAIN) {
        Some(domain) if remote => domain,
        _ => "localhost",
    };
    let host = format!("{}.{domain}", record.slug);
    if !route::is_host(&host) {
        return Err(internal(
            "the URL of the workspace is not a valid host name",
        ));
    }
    if !remote && context.settings.is_invalid(settings::PROXY_PORT) {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            format!("invalid {}: it must be a port number", settings::PROXY_PORT),
        ));
    }
    record.url = Some(context.settings.url(&host));
    env_file::prepare(context, record, &definition).await?;
    // Read before the command: it must not change what its containers are checked against.
    let (limits, applicable) = environment_limits(context, &definition, isolated)?;
    record.limits = Some(limits);
    record.step = Some(StartStep::Containers);
    context.store.save(record)?;

    let engine = context.engine_for_changes()?;
    engine.capabilities().await.map_err(engine_error)?;
    let edge = NetworkName::new(context.edge()).map_err(engine_error)?;
    let environment = context.settings.get(settings::ENV_NAME).unwrap_or_default();
    let owner = if environment.is_empty() {
        "local"
    } else {
        environment
    };
    let labels = Labels::new(ObjectKind::Infra, owner).map_err(engine_error)?;
    let network = NetworkSpec {
        name: edge.clone(),
        labels,
        internal: false,
    };
    engine
        .ensure_network(&network)
        .await
        .map_err(engine_error)?;

    // Read before the command, as the limits: it must not move what is protected.
    let mut mounts = mount_rules(context, &record.project, &record.worktree);
    lend_rules(context, record, &mut mounts)?;
    mounts.allow_ports(record.ports.values().copied());

    let (hook, port) = match &how {
        How::Command(argv) => {
            context
                .events
                .step("hook", "running the project's up command");
            let done = run_command(context, record, &definition, Hook::Up, argv).await;
            (done, WEB_PORT)
        }
        _ => {
            context
                .events
                .step("containers", "starting the containers the project declares");
            let declared = &definition.containers;
            let engine = engine.as_ref();
            let done =
                application::start(context, engine, record, declared, applicable, &edge).await;
            (done, FRONT_PORT)
        }
    };

    // Even when the command failed: what it started before failing is still running.
    let audited = async {
        // No slug is reserved meanwhile, so no object of a new workspace can be taken for ours.
        let _environment = context.store.lock_environment()?;
        let stored = context.store.load_all()?;
        let scope = context.scope(&record.slug, &stored)?;
        // Read now, unlike the rest: another workspace may have reserved some during the command.
        for other in stored.records.iter().filter(|r| r.slug != record.slug) {
            mounts.lend_ports(other.slug.clone(), other.ports.values().copied());
        }
        workspace::audit(engine.as_ref(), &scope, &applicable, STOP_GRACE, &mounts)
            .await
            .map_err(engine_error)
    }
    .await;
    // The route of an earlier `up` must not lead to containers that did not pass, or were not seen.
    if !matches!(&audited, Ok(report) if report.error_message().is_none()) {
        context
            .routes
            .remove(&record.slug)
            .map_err(|e| runtime(format!("cannot remove the route: {e}")))?;
    }
    let report = audited?;
    record.warnings = warnings(&report);
    for line in report.warnings() {
        context.events.warning(posture::LIMIT_EXCEEDED, &line);
    }
    for line in report.shared_warnings() {
        context.events.warning(posture::SHARED_MOUNT, &line);
    }
    if let Some(message) = report.error_message() {
        let mut message = message;
        for (name, _) in &report.stop_failures {
            message.push_str(&format!("; {name} could not be stopped and may still run"));
        }
        for (name, _) in &report.restart_failures {
            message.push_str(&format!(
                "; the restart policy of {name} could not be removed: remove the container"
            ));
        }
        return Err(ContractError::new(ErrorCode::PostureViolation, message));
    }
    hook?;

    record.step = Some(StartStep::Route);
    context.store.save(record)?;
    context.events.step("route", &format!("routing {host}"));
    context
        .routes
        .write(&record.slug, &host, remote, port)
        .map_err(|e| runtime(format!("cannot write the route: {e}")))?;
    wait(context, &host, remote, context.settings.proxy_port()).await
}

async fn ensure_worktree(
    context: &Context<'_>,
    git: &Git<'_>,
    project: &Project,
    input: &Input<'_>,
    record: &Record,
    new: bool,
) -> Result<(), ContractError> {
    let folder = project.worktrees();
    create_private_dir(&folder).map_err(|e| runtime(format!("cannot create {e}")))?;
    let elsewhere =
        || runtime("the worktrees folder of the project is a link: nothing is created through it");
    if canonical(&folder) != canonical(&project.dir).join("worktrees") {
        return Err(elsewhere());
    }
    let target = folder.join(&record.slug);
    if record.worktree != target {
        return Err(runtime(
            "the stored worktree is not at its place in the project",
        ));
    }
    let registered = git.worktrees(&project.repo).await?;
    let here = canonical(&target);
    let at_target = registered
        .iter()
        .skip(1)
        .find(|w| canonical(&w.path) == here);
    if exists(&target) {
        return match at_target {
            // An existing workspace keeps its worktree, whatever is checked out in it now.
            Some(found) if !new || found.branch.as_deref() == Some(input.branch) => Ok(()),
            _ => Err(
                runtime("something else is already at the place of the worktree")
                    .detail("path", target.display().to_string()),
            ),
        };
    }
    context.events.step(
        "worktree",
        &format!("creating worktree for {}", input.branch),
    );
    // A worktree deleted by hand is still registered.
    git.prune_worktrees(&project.repo).await?;
    let registered = git.worktrees(&project.repo).await?;
    if let Some(used) = registered
        .iter()
        .find(|w| w.branch.as_deref() == Some(input.branch))
    {
        return Err(ContractError::new(
            ErrorCode::WorktreeInUse,
            format!("{} is already checked out elsewhere", input.branch),
        )
        .detail("path", used.path.display().to_string()));
    }
    if !git.fetch(&project.repo).await? {
        context.events.warning(
            "fetch_failed",
            "could not fetch origin: using what is known",
        );
    }
    let local = format!("refs/heads/{}", input.branch);
    let remote = format!("refs/remotes/origin/{}", input.branch);
    let repo = &project.repo;
    if git.has_ref(repo, &local).await? {
        git.add_worktree(repo, &target, input.branch, None).await
    } else if git.has_ref(repo, &remote).await? {
        let from = Some((remote.as_str(), true));
        git.add_worktree(repo, &target, input.branch, from).await
    } else {
        let start = match input.base {
            Some(base) => git.commit_of(repo, base).await?,
            None => git.default_start(repo).await?,
        };
        let from = Some((start.as_str(), false));
        git.add_worktree(repo, &target, input.branch, from).await
    }
}

/// Accept Claude Code's "trust this folder" for the agents started in the worktree.
async fn trust(context: &Context<'_>, worktree: &Path) {
    let program = match &context.machine.programs {
        Some(dir) => Some(dir.join("claude-trust")),
        None => context.machine.in_home(".local/bin/claude-trust"),
    };
    let Some(program) = program.filter(|p| p.is_file()) else {
        return;
    };
    let args = [worktree.as_os_str()];
    let spec = Spec {
        program: &program,
        args: &args,
        cwd: Path::new("/"),
        env: &[],
        limit: TRUST_LIMIT,
    };
    let done = exec::capture(context.machine, &spec, 4096).await;
    if !done.is_ok_and(|d| d.code == Some(0)) {
        context.events.warning(
            "trust_failed",
            "claude-trust failed: agents will ask to trust the worktree",
        );
    }
}

/// What the containers of this workspace may not mount: the account's keys, the runtime folders
/// (engine, user services, user bus) and Spillway's folders, the clones and worktrees of every
/// project among them. Spillway's own exceptions: the workspace's worktree, and the shared
/// context of its group, read-only.
/// The audit also sees the containers of the workspaces whose names begin with this one's: each is
/// judged with the mounts of its own workspace.
fn lend_rules(
    context: &Context<'_>,
    record: &Record,
    mounts: &mut MountRules,
) -> Result<(), ContractError> {
    let longer = |slug: &str| slug != record.slug && slug.starts_with(&record.slug);
    let stored = context.store.load_all()?;
    for other in stored.records.iter().filter(|o| longer(&o.slug)) {
        let rules = mount_rules(context, &other.project, &other.worktree);
        mounts.lend(other.slug.clone(), rules);
    }
    for other in stored.foreign.iter().filter(|o| longer(&o.slug)) {
        // One whose file cannot be read here: its project is where the layout puts its worktree.
        let Some(worktree) = &other.worktree else {
            continue;
        };
        let inside = worktree.strip_prefix(&context.root).ok();
        let project = inside
            .and_then(|p| p.parent()?.parent()?.to_str())
            .unwrap_or_default();
        mounts.lend(other.slug.clone(), mount_rules(context, project, worktree));
    }
    Ok(())
}

fn mount_rules(context: &Context<'_>, project: &str, worktree: &Path) -> MountRules {
    const SPILLWAY: &str = "a Spillway folder of the environment";
    const RUNTIME: &str = "a runtime folder of the environment";
    let machine = context.machine;
    let mut rules = MountRules::default();
    // A protected folder that is a link is also protected where it leads.
    let mut forbid = |path: PathBuf, what: &str| {
        let real = canonical(&path);
        if real != path {
            rules.forbid(real, what);
        }
        rules.forbid(path, what);
    };
    if let Some(keys) = machine.in_home(".ssh") {
        forbid(keys, "the SSH folder of the account");
    }
    for folder in ["/run", "/var/run"] {
        forbid(PathBuf::from(folder), RUNTIME);
    }
    for folder in [
        ".config/spillway",
        ".local/state/spillway",
        ".cache/spillway",
    ] {
        if let Some(folder) = machine.in_home(folder) {
            forbid(folder, SPILLWAY);
        }
    }
    for folder in [
        "etc/spillway",
        "var/lib/spillway",
        "var/cache/spillway",
        "var/log/spillway",
        "usr/local/lib/spillway",
    ] {
        forbid(machine.path(folder), SPILLWAY);
    }
    forbid(context.root.clone(), SPILLWAY);
    // The Git folder of the project's clone is inside the root, and only warns (operator
    // decision, 2026-12-23). Like the worktree below, it is taken where the layout puts it.
    let git = Path::new(project).join("repo").join(".git");
    for base in [&context.root, &canonical(&context.root)] {
        rules.warn_only(
            base.join(&git),
            "the Git folder of the clone, shared by the project's workspaces and by Spillway",
        );
    }
    // The worktree and the context are allowed where the layout puts them, not where a link
    // planted at their place would lead.
    let root = canonical(&context.root);
    if let Ok(inside) = worktree.strip_prefix(&context.root) {
        rules.allow(root.join(inside));
    }
    rules.allow(worktree.to_path_buf());
    // The program of the workspace's front: nothing else is there.
    if let Some(slug) = worktree.file_name().and_then(OsStr::to_str) {
        rules.allow_read_only(application::front_dir(context, slug));
    }
    if let Some((group, _)) = project.split_once('/') {
        for base in [&context.root, &root] {
            rules.allow_read_only(base.join(group).join("context"));
        }
    }
    rules
}

/// `capped`: what the project declares only lowers the environment's values. An agent of an
/// isolated project may have written it.
fn environment_limits(
    context: &Context<'_>,
    definition: &Definition,
    capped: bool,
) -> Result<(ApplicableLimits, ResourceLimits), ContractError> {
    let get = |key: &str| context.settings.get(key);
    let environment = [
        get("SPILLWAY_WORKSPACE_CONTAINER_CPUS"),
        get("SPILLWAY_WORKSPACE_CONTAINER_MEMORY"),
        get("SPILLWAY_WORKSPACE_CONTAINER_PIDS"),
    ];
    let mut declared = definition.limits;
    if capped {
        let (_, most) = project::limits(environment, &DeclaredLimits::default())?;
        declared.cpus = declared.cpus.filter(|v| *v <= most.cpus());
        declared.memory_bytes = declared.memory_bytes.filter(|v| *v <= most.memory_bytes());
        declared.pids = declared.pids.filter(|v| *v <= most.pids());
    }
    project::limits(environment, &declared)
}

/// The program of a declared command: a name looked up in the system folders, or a file of the
/// worktree.
fn program(machine: &Machine, worktree: &Path, name: &str) -> Result<PathBuf, ContractError> {
    let failed = |why: &str| ContractError::new(ErrorCode::HookFailed, format!("{name}: {why}"));
    let name_only = !name.contains('/');
    if name_only {
        machine
            .program(name)
            .filter(|p| p.is_file())
            .ok_or_else(|| failed(&format!("not found in {SEARCH_PATH}")))
    } else if Path::new(name).is_absolute() {
        Err(failed("must be a path relative to the repository"))
    } else {
        project::inside(worktree, name)
            .filter(|p| p.is_file())
            .ok_or_else(|| failed("no such file in the worktree"))
    }
}

/// Run `workspace.up` or `workspace.down` of the project, from the worktree, without a shell.
pub async fn run_command(
    context: &Context<'_>,
    record: &mut Record,
    definition: &Definition,
    hook: Hook,
    argv: &[String],
) -> Result<(), ContractError> {
    let failed = |message: String| ContractError::new(ErrorCode::HookFailed, message);
    let Some((name, rest)) = argv.split_first() else {
        return Err(failed("the declared command is empty".into()));
    };
    let program = program(context.machine, &record.worktree, name)?;
    let limits = match &record.limits {
        Some(limits) => limits.clone(),
        None => environment_limits(context, definition, false)?.0,
    };
    let url = record.url.clone().unwrap_or_default();
    let host = route::host_in(&url);
    let workspace_name = format!("ws-{}", record.slug);
    let (cpus, pids) = (limits.cpus.to_string(), limits.pids.to_string());
    let capabilities: Vec<&str> = AddedCapability::ALL
        .iter()
        .map(|c| c.as_str().trim_start_matches("CAP_"))
        .collect();
    let capabilities = capabilities.join(" ");
    let shared = repo::group::shared_context(&context.root, &record.project);
    let shared = shared.as_deref().and_then(Path::to_str);
    let mut env = vec![
        ("SPILLWAY_WORKSPACE_SLUG", record.slug.as_str()),
        ("SPILLWAY_WORKSPACE_NAME", workspace_name.as_str()),
        ("SPILLWAY_WORKSPACE_HOST", host),
        ("SPILLWAY_WORKSPACE_URL", url.as_str()),
        (
            "SPILLWAY_ENV_NAME",
            context.settings.get(settings::ENV_NAME).unwrap_or_default(),
        ),
        (
            settings::RUNNER,
            context.settings.get(settings::RUNNER).unwrap_or_default(),
        ),
        ("SPILLWAY_EDGE_NETWORK", context.edge()),
        ("SPILLWAY_CONTAINER_CPUS", cpus.as_str()),
        ("SPILLWAY_CONTAINER_MEMORY", limits.memory.as_str()),
        ("SPILLWAY_CONTAINER_PIDS", pids.as_str()),
        ("SPILLWAY_CONTAINER_CAPABILITIES", capabilities.as_str()),
    ];
    // To mount read-only: the audit refuses anything else.
    env.extend(shared.map(|folder| ("SPILLWAY_GROUP_CONTEXT", folder)));
    let args: Vec<&OsStr> = rest.iter().map(OsStr::new).collect();
    let spec = Spec {
        program: &program,
        args: &args,
        cwd: &record.worktree,
        env: &env,
        limit: definition.timeout(
            context.settings.count(settings::HOOK_TIMEOUT),
            context.settings.count(settings::HOOK_TIMEOUT_MAX),
        ),
    };
    let mut kept = VecDeque::new();
    let mut sent = 0;
    // Last thing before the execution, on the very arguments that are run.
    approval::check(
        context,
        &record.project,
        Some(&record.slug),
        &hook,
        argv,
        &record.worktree,
        &definition.reads,
    )?;
    let done = exec::stream(context.machine, &spec, &mut |line| {
        if sent < MAX_OUTPUT_EVENTS {
            context.events.output("hook", line);
            sent += 1;
        }
        if kept.len() == KEPT_LINES {
            kept.pop_front();
        }
        kept.push_back(clean_text(line, KEPT_LINE_CHARS));
    })
    .await;
    let message = match done {
        Ok(Some(0)) => return Ok(()),
        Ok(Some(code)) => format!("{name} exited with status {code}"),
        Ok(None) => format!("{name} was ended by a signal"),
        Err(why) => format!("{name}: {why}"),
    };
    record.hook_output = kept.into();
    Err(failed(message))
}

fn warnings(report: &AuditReport) -> Vec<LimitWarning> {
    let mut found = Vec::new();
    for audit in &report.findings {
        for excess in &audit.excesses {
            let (resource, value, limit) = match *excess {
                Excess::Cpus { value, limit } => ("cpus", value, limit),
                Excess::Memory { value, limit } => ("memory", value as f64, limit as f64),
                Excess::Pids { value, limit } => ("pids", value as f64, limit as f64),
            };
            found.push(LimitWarning {
                code: posture::LIMIT_EXCEEDED.into(),
                container: audit.container.to_string(),
                criterion: excess.criterion(),
                resource: resource.into(),
                value,
                limit,
            });
        }
    }
    found
}

/// Debug builds let the tests shorten the wait.
fn url_wait() -> Duration {
    #[cfg(debug_assertions)]
    if let Ok(seconds) = std::env::var("SPILLWAY_TEST_WAIT_SECONDS") {
        if let Ok(seconds) = seconds.parse() {
            return Duration::from_secs(seconds);
        }
    }
    URL_WAIT
}

async fn wait(
    context: &Context<'_>,
    host: &str,
    tls: bool,
    port: u16,
) -> Result<(), ContractError> {
    context.events.step("wait", &format!("waiting for {host}"));
    let (started, limit) = (Instant::now(), url_wait());
    let mut warned = tls;
    loop {
        let status = route::probe(context.machine, host, tls, port).await;
        if route::responds(status) {
            return Ok(());
        }
        // Nothing at all on the local port: the wait will not end without a proxy.
        if status.is_none() && !warned {
            warned = true;
            context.events.warning(
                "proxy_unreachable",
                &format!("nothing answers on 127.0.0.1:{port}: see spillway-env setup"),
            );
        }
        if started.elapsed() >= limit {
            let answer = status.map_or("nothing".into(), |s| s.to_string());
            return Err(ContractError::new(
                ErrorCode::WorkspaceNotReady,
                format!("{host} still answers {answer}: check the containers of the workspace"),
            ));
        }
        tokio::time::sleep(URL_RETRY.min(limit)).await;
    }
}
