//! The operator's approval of a project's commands (`spec-spillway-env`, section 17): `up` and
//! `down` run only when their exact argv, and the content of the files it covers
//! ([`coverage`]), were approved on this environment.
//!
//! On a remote environment, approvals belong to the operator account ([`OperatorStore`]): the
//! agents' account, under which everything else runs, only reads them. That account cannot read
//! the worktrees, and the operator does not trust what the agents' account prints: it hands over
//! a copy (`project.review`), and the operator approves what they see of it.
//!
//! On a local environment, everything runs under one account: approvals are in its state folder,
//! and stop an unreviewed change, not an agent that sets out to forge one.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use spillway_common::approval::{self as shared, batch_fingerprint, fingerprint, Reviewed};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;
use spillway_common::operator::OperatorStore;
use spillway_common::request::{Actor, Request};
use spillway_project::definition::{MAX_BYTES, RULES_PATH};

use super::args::Args;
use super::coverage;
use super::project;
use super::store::{write_atomically, Store};
use super::{Context, Output, STATE_DIR};
use crate::machine::{open_untrusted, read_bounded, Machine};
use crate::settings::{self, Settings};

const FILE: &str = "approvals.json";
const MAX_FILE_BYTES: u64 = 1 << 20;
/// In the state folder: when each removed project was, in milliseconds.
const REMOVED: &str = "removed-projects.json";
const FORMAT: u32 = 1;
/// Fingerprints kept for one command of one project: branches may declare different ones.
const MAX_KEPT: usize = 16;
/// Contents in one answer.
const MAX_CONTENT_BYTES: usize = 4 << 20;
/// A copy given with `--from`: JSON may write a byte on six.
const MAX_COPY_BYTES: u64 = 32 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hook {
    Up,
    Down,
    TestsUnit,
    TestsE2e,
    /// The run of the rule of this name.
    Rule(String),
}

impl Hook {
    /// The command of a name `project::test_commands` gave.
    pub fn of_test(name: &str) -> Self {
        if name == "tests.e2e" {
            Self::TestsE2e
        } else {
            Self::TestsUnit
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Up => "workspace.up".into(),
            Self::Down => "workspace.down".into(),
            Self::TestsUnit => "tests.unit".into(),
            Self::TestsE2e => "tests.e2e".into(),
            Self::Rule(name) => format!("rules.{name}"),
        }
    }
}

/// Project, then command, then the approved fingerprints, the latest last.
type Approved = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// The file of the operator account.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Given {
    format: u32,
    /// As [`Approved`].
    projects: BTreeMap<String, BTreeMap<String, Vec<Grant>>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Grant {
    fingerprint: String,
    /// Milliseconds: a project removed since starts again with nothing approved.
    at: u64,
}

/// One command, as shown.
#[derive(Debug, Serialize)]
pub struct Command {
    #[serde(flatten)]
    pub reviewed: Reviewed,
    pub fingerprint: String,
    pub approved: bool,
}

/// A clone or a workspace whose commands cannot be read.
#[derive(Debug, Serialize)]
pub struct Skipped {
    pub project: String,
    pub workspace: Option<String>,
    pub message: String,
}

/// `project.review`.
#[derive(Debug, Serialize)]
pub struct Review {
    pub commands: Vec<Command>,
    pub skipped: Vec<Skipped>,
}

/// `project.approve`.
#[derive(Debug, Serialize)]
pub struct Approval {
    /// The definition the commands were read from; `None`: the copy handed to the operator.
    pub source: Option<String>,
    pub project: Option<String>,
    pub commands: Vec<Command>,
    /// Of every command shown: what `--fingerprint` takes.
    pub fingerprint: String,
    /// `false`: the commands are only shown.
    pub approved: bool,
    /// The workspace they were read from, if not the clone.
    pub workspace: Option<String>,
}

fn internal(message: String) -> ContractError {
    ContractError::new(ErrorCode::Internal, message)
}

fn not_permitted(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::NotPermitted, message)
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub fn operator_user(settings: &Settings) -> &str {
    settings
        .get(settings::OPERATOR_USER)
        .unwrap_or(settings::DEFAULT_OPERATOR_USER)
}

/// The operator account's own folder on a remote environment. The error says what is missing.
pub fn operator_store(machine: &Machine, settings: &Settings) -> Result<OperatorStore, String> {
    let name = operator_user(settings);
    let account = machine
        .account(name)
        .ok_or_else(|| format!("this environment has no operator account ({name})"))?;
    Ok(OperatorStore::new(&machine.root, account.uid))
}

/// Whether this environment can tell what the operator approved; `None` where approvals are only
/// declared.
pub fn state(machine: &Machine, settings: &Settings) -> Option<Result<(), String>> {
    (settings.kind == Kind::Remote).then(|| {
        let store = operator_store(machine, settings)?;
        given(&store).map(|_| ())
    })
}

fn load<T: Default + serde::de::DeserializeOwned>(file: &Path) -> Result<T, ContractError> {
    let failed = |why: String| internal(format!("cannot read {}: {why}", file.display()));
    match read_bounded(file, MAX_FILE_BYTES) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| failed(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(failed(e.to_string())),
    }
}

fn save(file: &Path, value: &impl Serialize) -> Result<(), ContractError> {
    let text = serde_json::to_vec(value).map_err(|e| internal(e.to_string()))?;
    write_atomically(file, &text, 0o600)
        .map_err(|e| internal(format!("cannot write {}: {e}", file.display())))
}

fn parse_given(bytes: Option<&[u8]>) -> Result<Given, String> {
    let Some(bytes) = bytes else {
        return Ok(Given::default());
    };
    let given: Given =
        serde_json::from_slice(bytes).map_err(|e| format!("{FILE} is not readable: {e}"))?;
    if given.format != FORMAT {
        return Err(format!("{FILE} has the unknown format {}", given.format));
    }
    Ok(given)
}

fn given(store: &OperatorStore) -> Result<Given, String> {
    parse_given(store.read(FILE, MAX_FILE_BYTES)?.as_deref())
}

/// What is approved here, read once.
struct Known {
    approved: Approved,
    /// Why nothing is, when it cannot be told.
    problem: Option<String>,
}

impl Known {
    fn read(context: &Context<'_>) -> Result<Self, ContractError> {
        let state = context.store.dir();
        if context.settings.kind == Kind::Local {
            return Ok(Self {
                approved: load(&state.join(FILE))?,
                problem: None,
            });
        }
        // Never a fallback to the file of this account: it may hold forged approvals.
        let given = operator_store(context.machine, &context.settings).and_then(|s| given(&s));
        let given = match given {
            Ok(given) => given,
            Err(problem) => {
                return Ok(Self {
                    approved: Approved::new(),
                    problem: Some(problem),
                })
            }
        };
        let removed: BTreeMap<String, u64> = load(&state.join(REMOVED))?;
        let mut approved = Approved::new();
        for (project, commands) in given.projects {
            let since = removed.get(&project).copied();
            let valid = |grants: Vec<Grant>| {
                let grants = grants.into_iter();
                grants
                    .filter(|g| since.is_none_or(|since| g.at > since))
                    .map(|g| g.fingerprint)
                    .collect()
            };
            let commands = commands.into_iter().map(|(name, g)| (name, valid(g)));
            approved.insert(project, commands.collect());
        }
        Ok(Self {
            approved,
            problem: None,
        })
    }

    fn has(&self, project: &str, command: &str, fingerprint: &str) -> bool {
        self.approved
            .get(project)
            .and_then(|commands| commands.get(command))
            .is_some_and(|list| list.iter().any(|f| f == fingerprint))
    }
}

/// Refuse an argv that was not approved for this command of the project, with the files of
/// `worktree` it covers as they are now. `reads`: see [`coverage::files`].
pub(super) fn check(
    context: &Context<'_>,
    project: &str,
    slug: Option<&str>,
    hook: &Hook,
    argv: &[String],
    worktree: &Path,
    reads: &[String],
) -> Result<(), ContractError> {
    let files = coverage::files(worktree, argv, reads)?;
    let wanted = fingerprint(argv, &files);
    let known = Known::read(context)?;
    if known.has(project, &hook.name(), &wanted) {
        return Ok(());
    }
    let workspace = slug.map_or_else(String::new, |slug| format!(" --workspace {slug}"));
    let how = if context.settings.kind == Kind::Local {
        format!(
            "the operator reviews it, then approves it, with `spillway-env project approve \
             {project}{workspace} --actor operator`"
        )
    } else {
        "the operator reviews and approves it from the desktop application, or with their own \
         account (`project review`, then `project approve --from`)"
            .into()
    };
    let problem = known.problem.map_or_else(String::new, |why| {
        format!(" Approvals cannot be used: {why}.")
    });
    Err(ContractError::new(
        ErrorCode::CommandNotApproved,
        format!(
            "the {} command of {project} was never approved on this environment, or it or a file \
             its approval covers has changed: {how}.{problem}",
            hook.name()
        ),
    )
    .detail("project", project)
    .detail("command", hook.name())
    .detail("argv", argv.to_vec())
    .detail(
        "files",
        files.into_iter().map(|f| f.path).collect::<Vec<_>>(),
    )
    .detail("fingerprint", wanted))
}

/// Forget what was approved for a project that is removed or renamed.
pub fn forget_project(machine: &Machine, project: &str) -> Result<(), ContractError> {
    let Some(state) = machine.in_home(STATE_DIR) else {
        return Ok(());
    };
    let store = Store::new(state);
    let _environment = store.lock_environment()?;
    if Settings::load(machine).kind == Kind::Remote {
        // The approvals themselves are the operator's.
        let file = store.dir().join(REMOVED);
        let mut removed: BTreeMap<String, u64> = load(&file)?;
        removed.insert(project.into(), now());
        return save(&file, &removed);
    }
    let file = store.dir().join(FILE);
    let mut approved: Approved = load(&file)?;
    if approved.remove(project).is_some() {
        save(&file, &approved)?;
    }
    Ok(())
}

/// The runs of the rules of a worktree. Rules that cannot be read leave nothing to approve.
fn rule_runs(worktree: &Path) -> Vec<(String, Vec<String>)> {
    project::inside(worktree, RULES_PATH)
        .and_then(|file| read_bounded(&file, MAX_BYTES as u64).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|text| project::rule_runs(&text))
        .unwrap_or_default()
}

/// Every command a folder of the project declares, with the files it covers.
fn declared(
    project: &str,
    folder: &Path,
    workspace: Option<&str>,
) -> Result<Vec<Reviewed>, ContractError> {
    let definition = project::definition(folder)?;
    let text = read_bounded(
        &folder.join(spillway_project::definition::DEFINITION_PATH),
        spillway_project::definition::MAX_BYTES as u64,
    )
    .ok()
    .and_then(|bytes| String::from_utf8(bytes).ok());
    // Tests still to be decided leave nothing to approve for them.
    let tests = text
        .and_then(|text| project::test_commands(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(name, argv)| (Hook::of_test(&name), Some(argv), &[][..]));
    let runs = rule_runs(folder)
        .into_iter()
        .map(|(name, argv)| (Hook::Rule(name), Some(argv), &[][..]));
    let reads = &definition.reads[..];
    [
        (Hook::Up, definition.up, reads),
        (Hook::Down, definition.down, reads),
    ]
    .into_iter()
    .chain(tests)
    .chain(runs)
    .filter_map(|(hook, argv, reads)| Some((hook, argv?, reads)))
    .map(|(hook, argv, reads)| {
        Ok(Reviewed {
            project: project.into(),
            command: hook.name(),
            files: coverage::files(folder, &argv, reads)?,
            argv,
            workspaces: workspace.map(str::to_string).into_iter().collect(),
        })
    })
    .collect()
}

/// The clone of a project, or the worktree of one of its workspaces.
fn folder_of(
    context: &Context<'_>,
    project: &project::Project,
    workspace: Option<&str>,
) -> Result<PathBuf, ContractError> {
    let Some(slug) = workspace else {
        return Ok(project.repo.clone());
    };
    let record = context.store.load(slug)?;
    if record.project != project.id {
        return Err(ContractError::invalid(format!(
            "{slug} is not a workspace of {}",
            project.id
        )));
    }
    Ok(record.worktree)
}

/// `project.review`: the copy the agents' account hands over. Without a project, what every
/// workspace and clone declares; a command declared the same by several is there once.
pub(super) fn review(context: &Context<'_>, args: &Args<'_>) -> Result<Output, ContractError> {
    let _repositories = context.store.lock_repositories()?;
    let workspace = args.text("workspace")?;
    let mut places = Vec::new();
    match args.text("project")? {
        Some(reference) => {
            let project = project::resolve(&context.root, reference)?;
            let folder = folder_of(context, &project, workspace)?;
            places.push((project.id, workspace.map(str::to_string), folder));
        }
        None if workspace.is_some() => {
            return Err(ContractError::invalid("`workspace` needs a `project`"))
        }
        None => {
            // The workspaces first: they are what the operator waits for.
            for record in context.store.load_all()?.records {
                if record.worktree.is_dir() {
                    places.push((record.project, Some(record.slug), record.worktree));
                }
            }
            for project in project::all(&context.root) {
                places.push((project.id, None, project.repo));
            }
        }
    }
    let pending_only = args.flag("pending")?;
    let mut room = MAX_CONTENT_BYTES;
    let contents = args.flag("contents")?;
    let known = Known::read(context)?;
    let mut review = Review {
        commands: Vec::new(),
        skipped: Vec::new(),
    };
    for (project, workspace, folder) in places {
        let found = match declared(&project, &folder, workspace.as_deref()) {
            Ok(found) => found,
            Err(e) => {
                review.skipped.push(Skipped {
                    project,
                    workspace,
                    message: e.message,
                });
                continue;
            }
        };
        for reviewed in found {
            let fingerprint = reviewed.fingerprint();
            let same = review.commands.iter_mut().find(|c| {
                c.fingerprint == fingerprint
                    && c.reviewed.project == reviewed.project
                    && c.reviewed.command == reviewed.command
            });
            if let Some(same) = same {
                same.reviewed.workspaces.extend(reviewed.workspaces);
                continue;
            }
            let approved = known.has(&project, &reviewed.command, &fingerprint);
            if approved && pending_only {
                continue;
            }
            if review.commands.len() == shared::MAX_COMMANDS {
                review.skipped.push(Skipped {
                    project: project.clone(),
                    workspace: workspace.clone(),
                    message: "too many commands to review: approve some first".into(),
                });
                break;
            }
            let mut command = Command {
                reviewed,
                fingerprint,
                approved,
            };
            if contents {
                let files = std::mem::take(&mut command.reviewed.files);
                command.reviewed.files = coverage::with_text(&folder, files, &mut room);
                command.fingerprint = command.reviewed.fingerprint();
            }
            review.commands.push(command);
        }
    }
    Ok(Output::Review(review))
}

/// `--from <file>`, or `-` for the standard input: what `project review --json` printed, whole or
/// its `data` alone. The error is a usage message.
pub fn read_copy(from: &str) -> Result<Value, String> {
    let cannot = |why: String| format!("cannot read the commands to approve: {why}");
    let mut bytes = Vec::new();
    let read = |input: &mut dyn Read, bytes: &mut Vec<u8>| {
        input.take(MAX_COPY_BYTES + 1).read_to_end(bytes)
    };
    match from {
        "-" => read(&mut io::stdin().lock(), &mut bytes),
        path => open_untrusted(Path::new(path)).and_then(|mut file| read(&mut file, &mut bytes)),
    }
    .map_err(|e| cannot(e.to_string()))?;
    if bytes.len() as u64 > MAX_COPY_BYTES {
        return Err(cannot(format!("more than {MAX_COPY_BYTES} bytes")));
    }
    let mut value: Value =
        serde_json::from_slice(&bytes).map_err(|_| cannot("not valid JSON".into()))?;
    if let Some(data) = value.get_mut("data") {
        value = data.take();
    }
    match value.get_mut("commands") {
        Some(commands) => Ok(commands.take()),
        None => Err(cannot("no `commands` in it".into())),
    }
}

/// The copy a request carries.
fn copy(request: &Request) -> Result<Option<Vec<Reviewed>>, ContractError> {
    let Some(value) = request.args.get("commands").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let commands: Vec<Reviewed> = serde_json::from_value(value.clone())
        .map_err(|_| ContractError::invalid("`commands` is not what `project review` gives"))?;
    shared::received(commands).map(Some)
}

fn changed(what: &str) -> ContractError {
    ContractError::new(
        ErrorCode::CommandNotApproved,
        format!(
            "nothing was approved: {what}, or files they cover, changed since they were reviewed, \
             or this is not their fingerprint: read them again with `project approve` without \
             --fingerprint"
        ),
    )
}

/// `project.approve`. Without a fingerprint, the commands are only shown, with theirs. With it,
/// they are approved if they still have that fingerprint: what is compared, saved and shown comes
/// from one reading.
pub(super) fn approve(
    context: &Context<'_>,
    request: &Request,
    args: &Args<'_>,
) -> Result<Output, ContractError> {
    let copy = copy(request)?;
    let fingerprint = args.text("fingerprint")?;
    let reference = args.text("project")?;
    let workspace = args.text("workspace")?;
    if context.settings.kind == Kind::Remote {
        let name = operator_user(&context.settings);
        let account = context.machine.account(name);
        // The account decides, whatever the request declares.
        if account.is_some() && account.map(|a| a.uid) == context.machine.uid {
            let copy = copy.ok_or_else(|| {
                ContractError::invalid(
                    "the operator account cannot read the projects: give what `project review` \
                     printed under the agents' account, with --from",
                )
            })?;
            if reference.is_some() || workspace.is_some() {
                return Err(ContractError::invalid(
                    "with --from, the copy says the projects",
                ));
            }
            return approve_copy(context, copy, fingerprint);
        }
        if fingerprint.is_some() || copy.is_some() {
            return Err(not_permitted(format!(
                "only the operator account ({name}) approves commands"
            )));
        }
    }
    if request.actor != Actor::Operator {
        return Err(not_permitted(
            "only the operator approves commands: `--actor operator`, or the identity of \
             `spillway-env identity export --human`",
        ));
    }
    if let Some(copy) = copy {
        if reference.is_some() || workspace.is_some() {
            return Err(ContractError::invalid(
                "with --from, the copy says the projects",
            ));
        }
        return approve_copy(context, copy, fingerprint);
    }
    let _repositories = context.store.lock_repositories()?;
    let project = project::resolve(&context.root, args.required("project")?)?;
    let folder = folder_of(context, &project, workspace)?;
    let commands = declared(&project.id, &folder, workspace)?;
    if commands.is_empty() {
        return Err(ContractError::invalid(format!(
            "{} declares no command to approve",
            folder.display()
        )));
    }
    let shown = batch_fingerprint(&commands);
    if fingerprint.is_some_and(|reviewed| reviewed != shown) {
        return Err(
            changed(&format!("the commands of {}", project.id)).detail("project", project.id)
        );
    }
    if fingerprint.is_some() {
        save_here(context, &commands)?;
    }
    let source = folder.join(spillway_project::definition::DEFINITION_PATH);
    Ok(shown_as(
        commands,
        shown,
        fingerprint.is_some(),
        Some(source.display().to_string()),
        Some(project.id),
        workspace,
    ))
}

/// On a local environment, which has one account.
fn save_here(context: &Context<'_>, commands: &[Reviewed]) -> Result<(), ContractError> {
    let _environment = context.store.lock_environment()?;
    let file = context.store.dir().join(FILE);
    let mut approved: Approved = load(&file)?;
    for command in commands {
        let entry = approved.entry(command.project.clone()).or_default();
        let list = entry.entry(command.command.clone()).or_default();
        keep_last(list, command.fingerprint(), |f| f);
    }
    save(&file, &approved)
}

/// From a copy whose hashes were computed again: under the operator account, or on a local
/// environment.
fn approve_copy(
    context: &Context<'_>,
    commands: Vec<Reviewed>,
    fingerprint: Option<&str>,
) -> Result<Output, ContractError> {
    let shown = batch_fingerprint(&commands);
    if fingerprint.is_some_and(|reviewed| reviewed != shown) {
        return Err(changed("the commands"));
    }
    // What gives the fingerprint to approve has to show what it stands for.
    let hidden = commands
        .iter()
        .flat_map(|c| &c.files)
        .find(|f| f.sha256.is_some() && f.content.is_none() && f.omitted.is_none());
    if let (Some(file), None) = (hidden, fingerprint) {
        return Err(ContractError::invalid(format!(
            "the copy does not hold the content of {:?}: make it with `project review --contents`",
            file.path
        )));
    }
    if fingerprint.is_some() && context.settings.kind == Kind::Local {
        save_here(context, &commands)?;
    } else if fingerprint.is_some() {
        let not_ready = |why: String| ContractError::new(ErrorCode::NotConfigured, why);
        let store = operator_store(context.machine, &context.settings).map_err(not_ready)?;
        let at = now();
        store
            .update(FILE, MAX_FILE_BYTES, |before| {
                let mut given = parse_given(before.as_deref())?;
                given.format = FORMAT;
                for command in &commands {
                    let project = given.projects.entry(command.project.clone()).or_default();
                    let list = project.entry(command.command.clone()).or_default();
                    let fingerprint = command.fingerprint();
                    keep_last(list, Grant { fingerprint, at }, |g| &g.fingerprint);
                }
                serde_json::to_vec(&given).map_err(|e| e.to_string())
            })
            .map_err(not_ready)?;
    }
    let approved = fingerprint.is_some();
    Ok(shown_as(commands, shown, approved, None, None, None))
}

/// Put `item` last, once, and drop the oldest above [`MAX_KEPT`].
fn keep_last<T>(list: &mut Vec<T>, item: T, fingerprint: impl Fn(&T) -> &String) {
    list.retain(|f| fingerprint(f) != fingerprint(&item));
    list.push(item);
    list.drain(..list.len().saturating_sub(MAX_KEPT));
}

fn shown_as(
    commands: Vec<Reviewed>,
    fingerprint: String,
    approved: bool,
    source: Option<String>,
    project: Option<String>,
    workspace: Option<&str>,
) -> Output {
    let commands = commands
        .into_iter()
        .map(|reviewed| Command {
            fingerprint: reviewed.fingerprint(),
            reviewed,
            approved,
        })
        .collect();
    Output::Approval(Approval {
        source,
        project,
        commands,
        fingerprint,
        approved,
        workspace: workspace.map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_project_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: dir.path().join("root"),
            home: Some(dir.path().to_path_buf()),
            programs: None,
            uid: Some(1000),
            session: None,
        };
        let file = dir.path().join(STATE_DIR).join(FILE);
        let entry = || BTreeMap::from([("workspace.up".to_string(), vec!["f".to_string()])]);
        let both = Approved::from([("a".into(), entry()), ("b".into(), entry())]);
        save(&file, &both).unwrap();
        forget_project(&machine, "a").unwrap();
        let left: Approved = load(&file).unwrap();
        assert_eq!(left.into_keys().collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn the_last_approvals_are_kept_once_each() {
        let mut list: Vec<String> = Vec::new();
        for n in 0..20 {
            keep_last(&mut list, n.to_string(), |f| f);
        }
        keep_last(&mut list, "10".into(), |f| f);
        assert_eq!(list.len(), MAX_KEPT);
        assert_eq!((list[0].as_str(), list[15].as_str()), ("4", "10"));
        assert_eq!(list.iter().filter(|f| *f == "10").count(), 1);
    }

    #[test]
    fn a_file_of_the_operator_that_cannot_be_read_approves_nothing() {
        assert!(parse_given(None).unwrap().projects.is_empty());
        for bad in [
            "",
            "not json",
            r#"{"projects":{}}"#,
            r#"{"format":2,"projects":{}}"#,
        ] {
            assert!(parse_given(Some(bad.as_bytes())).is_err(), "{bad}");
        }
    }
}
