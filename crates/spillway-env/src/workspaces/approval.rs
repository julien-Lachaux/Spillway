//! The operator's approval of a project's commands (`spec-spillway-env`, section 17): `up` and
//! `down` run only when their exact argv, and the content of the files it covers
//! ([`coverage`]), were approved on this environment.
//!
//! The approvals are in the state folder of the agent account, the only place this program can
//! write: they stop an unreviewed change, not an agent that sets out to forge one.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::Actor;
use spillway_project::definition::{MAX_BYTES, RULES_PATH};

use super::coverage::{self, CoveredFile};
use super::project;
use super::store::{write_atomically, Store};
use super::{Context, Output, STATE_DIR};
use crate::machine::{read_bounded, Machine};

const FILE: &str = "approvals.json";
const MAX_FILE_BYTES: u64 = 1 << 20;
/// Fingerprints kept for one command of one project: branches may declare different ones.
const MAX_KEPT: usize = 16;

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

#[derive(Debug, Serialize)]
pub struct Command {
    pub command: String,
    pub argv: Vec<String>,
    /// The files whose content the approval covers too.
    pub files: Vec<CoveredFile>,
    pub fingerprint: String,
}

#[derive(Debug, Serialize)]
pub struct Approval {
    pub project: String,
    /// The definition the commands were read from.
    pub source: String,
    pub commands: Vec<Command>,
    /// Of the project and every command shown: what `--fingerprint` takes.
    pub fingerprint: String,
    /// `false`: the commands are only shown.
    pub approved: bool,
    /// The workspace they were read from, if not the clone.
    pub workspace: Option<String>,
}

/// SHA-256 of the argv as a JSON array, or of an object that also holds the covered files: no
/// two commands give the same text. Without files it is what it was before they were covered, so
/// that these approvals stay valid.
pub fn fingerprint(argv: &[String], files: &[CoveredFile]) -> String {
    if files.is_empty() {
        digest(&Value::from(argv))
    } else {
        digest(&json!({"argv": argv, "files": files}))
    }
}

/// What the operator reviews at once: the project, and each command with its argv and files.
fn review_fingerprint(project: &str, commands: &[Command]) -> String {
    let commands: Vec<_> = commands
        .iter()
        .map(|c| json!([c.command, c.fingerprint]))
        .collect();
    digest(&json!([project, commands]))
}

fn digest(value: &Value) -> String {
    coverage::hex(value.to_string().as_bytes())
}

fn internal(message: String) -> ContractError {
    ContractError::new(ErrorCode::Internal, message)
}

fn file(state: &Path) -> PathBuf {
    state.join(FILE)
}

fn load(state: &Path) -> Result<Approved, ContractError> {
    let file = file(state);
    let failed = |why: String| internal(format!("cannot read {}: {why}", file.display()));
    match read_bounded(&file, MAX_FILE_BYTES) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| failed(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Approved::new()),
        Err(e) => Err(failed(e.to_string())),
    }
}

fn save(state: &Path, approved: &Approved) -> Result<(), ContractError> {
    let text = serde_json::to_vec(approved).map_err(|e| internal(e.to_string()))?;
    write_atomically(&file(state), &text, 0o600)
        .map_err(|e| internal(format!("cannot write the approvals: {e}")))
}

/// Refuse an argv that was not approved for this command of the project, with the files of
/// `worktree` it covers as they are now. `reads`: see [`coverage::files`].
pub fn check(
    state: &Path,
    project: &str,
    slug: Option<&str>,
    hook: &Hook,
    argv: &[String],
    worktree: &Path,
    reads: &[String],
) -> Result<(), ContractError> {
    let files = coverage::files(worktree, argv, reads)?;
    let wanted = fingerprint(argv, &files);
    let approved = load(state)?;
    let known = approved.get(project).and_then(|p| p.get(&hook.name()));
    if known.is_some_and(|list| list.contains(&wanted)) {
        return Ok(());
    }
    let workspace = slug.map_or_else(String::new, |slug| format!("--workspace {slug} "));
    Err(ContractError::new(
        ErrorCode::CommandNotApproved,
        format!(
            "the {} command of {project} was never approved on this environment, or it or a file \
             its approval covers has changed: the operator reviews it, then approves it, with \
             `spillway-env project approve {project} {workspace}--actor operator`",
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
    let mut approved = load(store.dir())?;
    if approved.remove(project).is_some() {
        save(store.dir(), &approved)?;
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

/// `project.approve`: the commands of the clone's checkout, or of a workspace's worktree.
/// Without `reviewed`, they are only shown, with their fingerprint. With it, they are approved if
/// they still have that fingerprint: what is compared, saved and shown comes from one reading.
pub(super) fn approve(
    context: &Context<'_>,
    actor: &Actor,
    reference: &str,
    workspace: Option<&str>,
    reviewed: Option<&str>,
) -> Result<Output, ContractError> {
    if *actor != Actor::Operator {
        return Err(ContractError::new(
            ErrorCode::NotPermitted,
            "only the operator approves commands: `--actor operator`, or the identity of \
             `spillway-env identity export --human`",
        ));
    }
    let _repositories = context.store.lock_repositories()?;
    let project = project::resolve(&context.root, reference)?;
    let folder = match workspace {
        None => project.repo.clone(),
        Some(slug) => {
            let record = context.store.load(slug)?;
            if record.project != project.id {
                return Err(ContractError::invalid(format!(
                    "{slug} is not a workspace of {}",
                    project.id
                )));
            }
            record.worktree
        }
    };
    let definition = project::definition(&folder)?;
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
    let runs = rule_runs(&folder)
        .into_iter()
        .map(|(name, argv)| (Hook::Rule(name), Some(argv), &[][..]));
    let reads = &definition.reads[..];
    let commands = [
        (Hook::Up, definition.up, reads),
        (Hook::Down, definition.down, reads),
    ]
    .into_iter()
    .chain(tests)
    .chain(runs)
    .filter_map(|(hook, argv, reads)| Some((hook, argv?, reads)))
    .map(|(hook, argv, reads)| {
        let files = coverage::files(&folder, &argv, reads)?;
        Ok(Command {
            command: hook.name(),
            fingerprint: fingerprint(&argv, &files),
            argv,
            files,
        })
    })
    .collect::<Result<Vec<_>, ContractError>>()?;
    if commands.is_empty() {
        return Err(ContractError::invalid(format!(
            "{} declares no command to approve",
            folder.display()
        )));
    }
    let shown = review_fingerprint(&project.id, &commands);
    if reviewed.is_some_and(|reviewed| reviewed != shown) {
        return Err(ContractError::new(
            ErrorCode::CommandNotApproved,
            format!(
                "nothing was approved: the commands of {}, or files they cover, changed since they \
                 were reviewed, or this is not their fingerprint: read them again with `project approve` without \
                 --fingerprint",
                project.id
            ),
        )
        .detail("project", project.id));
    }
    if reviewed.is_some() {
        let _environment = context.store.lock_environment()?;
        let mut approved = load(context.store.dir())?;
        let entry = approved.entry(project.id.clone()).or_default();
        for command in &commands {
            let list = entry.entry(command.command.clone()).or_default();
            list.retain(|f| *f != command.fingerprint);
            list.push(command.fingerprint.clone());
            list.drain(..list.len().saturating_sub(MAX_KEPT));
        }
        save(context.store.dir(), &approved)?;
    }
    Ok(Output::Approval(Approval {
        project: project.id,
        source: folder
            .join(spillway_project::definition::DEFINITION_PATH)
            .display()
            .to_string(),
        commands,
        fingerprint: shown,
        approved: reviewed.is_some(),
        workspace: workspace.map(str::to_string),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_fingerprint_is_of_the_exact_list() {
        let fingerprint = |argv: &[String]| super::fingerprint(argv, &[]);
        let base = fingerprint(&argv(&["a", "b c"]));
        assert_eq!(base.len(), 64);
        for other in [&["a b", "c"][..], &["a", "b", "c"], &["b c", "a"], &["a"]] {
            assert_ne!(fingerprint(&argv(other)), base, "{other:?}");
        }
    }

    #[test]
    fn a_fingerprint_covers_the_content_of_the_files() {
        let up = argv(&["sh", "up.sh"]);
        let of = |path: &str, sha256: Option<&str>| {
            let file = CoveredFile {
                path: path.into(),
                sha256: sha256.map(str::to_string),
            };
            fingerprint(&up, &[file])
        };
        let all = [
            fingerprint(&up, &[]),
            of("up.sh", Some("a")),
            of("up.sh", Some("b")),
            of("up.sh", None),
            of("other.sh", Some("a")),
        ];
        let distinct: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(distinct.len(), all.len());
    }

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
        let state = dir.path().join(STATE_DIR);
        let entry = || BTreeMap::from([("workspace.up".to_string(), vec!["f".to_string()])]);
        let both = Approved::from([("a".into(), entry()), ("b".into(), entry())]);
        save(&state, &both).unwrap();
        forget_project(&machine, "a").unwrap();
        assert_eq!(load(&state).unwrap().into_keys().collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn only_the_approved_argv_of_the_command_passes() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path();
        let up = argv(&["make", "up"]);
        let refused = |project: &str, hook, argv: &[String]| {
            let error = check(state, project, Some("demo-x"), &hook, argv, state, &[]).unwrap_err();
            assert_eq!(error.code, ErrorCode::CommandNotApproved);
            assert!(error.message.contains("project approve"), "{error}");
        };
        refused("demo", Hook::Up, &up);
        let list = BTreeMap::from([("workspace.up".to_string(), vec![fingerprint(&up, &[])])]);
        save(state, &Approved::from([("demo".to_string(), list)])).unwrap();
        check(state, "demo", None, &Hook::Up, &up, state, &[]).unwrap();
        refused("demo", Hook::Down, &up);
        // The same command, approved for something else.
        refused("demo", Hook::Rule("nightly".into()), &up);
        refused("other", Hook::Up, &up);
        refused("demo", Hook::Up, &argv(&["make", "up", "-j"]));

        std::fs::write(file(state), "not json").unwrap();
        let error = check(state, "demo", None, &Hook::Up, &up, state, &[]).unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
    }
}
