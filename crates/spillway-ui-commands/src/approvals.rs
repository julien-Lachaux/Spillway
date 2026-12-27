//! The commands that wait for the operator's approval, and their approval.
//!
//! What an environment gives is a copy made by the account of the agents. The fingerprints are
//! computed again here from what is shown, and only what was shown can be approved.

use std::collections::BTreeMap;
use std::thread;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway::client::Problem;
use spillway::operator::{Key, Passphrase, Refused, Unlock};
use spillway::transport::Program;
use spillway_common::approval::{self, batch_fingerprint, CoveredFile, Omitted, Reviewed};
use spillway_routing::plain;
use spillway_ui_data::{diff, whole, Kind, Line, Status, Unapproved};

use crate::app::{lock, now, App};
use crate::{settings, CommandError, Fleet};

/// One command as the view shows it.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ToApprove {
    environment: String,
    project: String,
    command: String,
    workspaces: Vec<String>,
    argv: Vec<String>,
    /// The arguments approved last from this workstation, when they are others.
    argv_before: Option<Vec<String>>,
    files: Vec<File>,
    /// Computed here from what is above.
    fingerprint: String,
}

#[derive(Debug, Clone, Serialize)]
struct File {
    path: String,
    /// Against what was approved last from this workstation.
    state: FileState,
    /// `false`: the project names it, and it is not there.
    exists: bool,
    /// Why its content cannot be shown.
    omitted: Option<Omitted>,
    /// Of a file that cannot be shown: to compare with the one read elsewhere.
    sha256: Option<String>,
    /// Whether `lines` are the changes, or the whole content.
    compared: bool,
    /// None for an unchanged file.
    lines: Vec<Line>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum FileState {
    /// Nothing is known here of an approval of this command.
    Unknown,
    Added,
    Changed,
    Same,
    /// The command no longer covers it.
    Removed,
}

/// A clone or a workspace whose commands cannot be read.
#[derive(Debug, Serialize)]
struct NotRead {
    environment: String,
    project: String,
    workspace: Option<String>,
    message: String,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct Approvals {
    items: Vec<ToApprove>,
    skipped: Vec<NotRead>,
    /// Environments that did not say.
    missing: Vec<String>,
}

/// One command the operator approves, as the view showed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Chosen {
    environment: String,
    project: String,
    command: String,
    fingerprint: String,
}

/// What came of a batch: an environment may refuse after another accepted.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Approved {
    approved: Vec<Chosen>,
    failed: Vec<Failed>,
}

#[derive(Debug, Serialize)]
struct Failed {
    environment: String,
    #[serde(flatten)]
    error: CommandError,
}

/// What the view was given, kept to approve that and nothing else.
#[derive(Debug)]
pub(crate) struct Shown {
    environment: String,
    fingerprint: String,
    reviewed: Reviewed,
}

impl Shown {
    fn is(&self, chosen: &Chosen) -> bool {
        self.environment == chosen.environment
            && self.reviewed.project == chosen.project
            && self.reviewed.command == chosen.command
            && self.fingerprint == chosen.fingerprint
    }
}

/// `project.review`, checked: the fingerprints of the answer are not used.
#[derive(Deserialize)]
struct Review {
    commands: Vec<Reviewed>,
    #[serde(default)]
    skipped: Vec<Skipped>,
}

#[derive(Deserialize)]
struct Skipped {
    project: String,
    workspace: Option<String>,
    message: String,
}

fn review(fleet: &impl Fleet, environment: &str, contents: bool) -> Result<Review, Problem> {
    let mut args = Map::from_iter([("pending".to_string(), true.into())]);
    if contents {
        args.insert("contents".into(), true.into());
    }
    let data = fleet.call(environment, Program::Env, "project.review", args)?;
    let mut review: Review = spillway::client::typed(data)?;
    if !review.commands.is_empty() {
        review.commands = approval::received(review.commands).map_err(Problem::Refused)?;
    }
    Ok(review)
}

/// Without the contents: what waits, for the snapshot of an environment.
pub(crate) fn pending(fleet: &impl Fleet, environment: &str) -> Result<Vec<Unapproved>, Problem> {
    let found = review(fleet, environment, false)?.commands;
    Ok(found
        .into_iter()
        .map(|c| Unapproved {
            fingerprint: c.fingerprint(),
            project: c.project,
            command: c.command,
            workspaces: c.workspaces.iter().map(|w| plain(w)).collect(),
        })
        .collect())
}

/// The text of an agent, with what would hide or reorder something written out.
fn visible(text: &str) -> String {
    let parts: Vec<String> = text.split('\t').map(plain).collect();
    parts.join("\t")
}

fn lines(of: Vec<Line>) -> Vec<Line> {
    of.into_iter()
        .map(|line| match line {
            Line::Same { text } => Line::Same {
                text: visible(&text),
            },
            Line::Added { text } => Line::Added {
                text: visible(&text),
            },
            Line::Removed { text } => Line::Removed {
                text: visible(&text),
            },
            skipped @ Line::Skipped { .. } => skipped,
        })
        .collect()
}

/// `before`: the same command as it was approved last, if known.
fn shown_file(file: &CoveredFile, before: Option<&Reviewed>) -> File {
    let old = before.and_then(|b| b.files.iter().find(|f| f.path == file.path));
    let state = match (before, old) {
        (None, _) => FileState::Unknown,
        (Some(_), None) => FileState::Added,
        (Some(_), Some(old)) if old.sha256 == file.sha256 => FileState::Same,
        _ => FileState::Changed,
    };
    let old_text = old.and_then(|f| f.content.as_deref());
    // A file that is gone, or was not there, is compared as an empty one.
    let gone = file.sha256.is_none();
    let was_absent = old.is_some_and(|f| f.sha256.is_none());
    let (compared, shown) = match (state, old_text, file.content.as_deref()) {
        (FileState::Same, ..) => (true, Vec::new()),
        (FileState::Changed, Some(old), Some(new)) => (true, diff(old, new)),
        (FileState::Changed, Some(old), None) if gone => (true, diff(old, "")),
        (FileState::Changed, None, Some(new)) if was_absent => (true, diff("", new)),
        (_, _, Some(new)) => (false, whole(new)),
        _ => (false, Vec::new()),
    };
    File {
        path: visible(&file.path),
        state,
        exists: !gone,
        omitted: file.omitted,
        sha256: file.omitted.and(file.sha256.clone()),
        compared,
        lines: lines(shown),
    }
}

fn shown(environment: &str, of: &Reviewed, before: Option<&Reviewed>) -> ToApprove {
    let words = |argv: &[String]| argv.iter().map(|a| plain(a)).collect::<Vec<_>>();
    let mut files: Vec<File> = of.files.iter().map(|f| shown_file(f, before)).collect();
    let left = before.iter().flat_map(|b| &b.files);
    files.extend(
        left.filter(|old| !of.files.iter().any(|f| f.path == old.path))
            .map(|old| File {
                path: visible(&old.path),
                state: FileState::Removed,
                exists: true,
                omitted: None,
                sha256: None,
                compared: true,
                lines: Vec::new(),
            }),
    );
    ToApprove {
        environment: environment.into(),
        project: of.project.clone(),
        command: of.command.clone(),
        workspaces: of.workspaces.iter().map(|w| plain(w)).collect(),
        argv: words(&of.argv),
        argv_before: before.filter(|b| b.argv != of.argv).map(|b| words(&b.argv)),
        files,
        fingerprint: of.fingerprint(),
    }
}

/// A file whose content is neither there nor said to be left out.
fn hidden(of: &Reviewed) -> bool {
    of.files
        .iter()
        .any(|f| f.sha256.is_some() && f.content.is_none() && f.omitted.is_none())
}

fn changed() -> CommandError {
    CommandError::new(
        "review_changed",
        "a command or a file changed since it was shown: nothing was approved",
    )
}

/// By `<project> <command>`: neither holds a space.
type Remembered = BTreeMap<String, Reviewed>;

fn key_of(of: &Reviewed) -> String {
    format!("{} {}", of.project, of.command)
}

impl<F: Fleet> App<F> {
    pub(crate) fn is_remote(&self, environment: &str) -> Result<bool, CommandError> {
        let members = self
            .fleet
            .members()
            .map_err(|e| CommandError::new("local_data", e))?;
        Ok(members
            .iter()
            .any(|m| m.name.as_deref() == Some(environment) && m.address.is_some()))
    }

    /// The key of the operator, and what opens it: the passphrase given with this command, or
    /// `ssh-agent` where the operator chose it.
    pub(crate) fn operator_key(
        &self,
        passphrase: Option<String>,
    ) -> Result<(Key, Unlock), CommandError> {
        let settings::Approvals {
            ssh_agent,
            user,
            key,
        } = settings::load(&self.config)?.approvals;
        let key = Key::new(user.as_deref(), key).map_err(|e| CommandError::new("local_data", e))?;
        if ssh_agent {
            return Ok((key, Unlock::Agent));
        }
        let passphrase = passphrase.and_then(Passphrase::new).ok_or_else(|| {
            CommandError::new(
                "passphrase_required",
                "the passphrase of the operator key is needed",
            )
        })?;
        Ok((key, Unlock::Passphrase(passphrase)))
    }

    /// What waits for an approval on every environment, with the content of the files.
    pub(crate) fn approvals(&self) -> Result<Approvals, CommandError> {
        let environments = self.environments()?;
        let fleet = &self.fleet;
        let answers: Vec<(&str, Option<Review>)> = thread::scope(|scope| {
            let calls: Vec<_> = environments
                .iter()
                .filter(|s| s.status != Status::Absent)
                .filter_map(|s| Some((s.name.as_deref()?, s.status)))
                .map(|(name, status)| {
                    let ask = move || {
                        (status == Status::Ok)
                            .then(|| review(fleet, name, true).ok())
                            .flatten()
                    };
                    (name, scope.spawn(ask))
                })
                .collect();
            calls
                .into_iter()
                .map(|(name, call)| (name, call.join().unwrap_or_default()))
                .collect()
        });
        let mut all = Approvals::default();
        let mut kept = Vec::new();
        for (name, answer) in answers {
            let Some(answer) = answer else {
                all.missing.push(name.into());
                continue;
            };
            let before = self.remembered_approvals(name)?;
            for reviewed in answer.commands {
                if hidden(&reviewed) {
                    all.skipped.push(NotRead {
                        environment: name.into(),
                        message: format!(
                            "{}: the environment did not give the content of every file",
                            reviewed.command
                        ),
                        project: reviewed.project,
                        workspace: None,
                    });
                    continue;
                }
                let item = shown(name, &reviewed, before.get(&key_of(&reviewed)));
                kept.push(Shown {
                    environment: name.into(),
                    fingerprint: item.fingerprint.clone(),
                    reviewed,
                });
                all.items.push(item);
            }
            all.skipped
                .extend(answer.skipped.into_iter().map(|s| NotRead {
                    environment: name.into(),
                    project: plain(&s.project),
                    workspace: s.workspace.as_deref().map(plain),
                    message: plain(&s.message),
                }));
        }
        *lock(&self.reviewed) = kept;
        Ok(all)
    }

    /// Approve what was shown, as it was shown. Everything is read again first: if one command
    /// is not what it was, nothing is approved.
    pub(crate) fn approve(
        &self,
        chosen: &[Chosen],
        passphrase: Option<String>,
    ) -> Result<Approved, CommandError> {
        let mut batch: BTreeMap<&str, Vec<Reviewed>> = BTreeMap::new();
        {
            let shown = lock(&self.reviewed);
            for one in chosen {
                let found = shown.iter().find(|s| s.is(one)).ok_or_else(changed)?;
                let of_environment = batch.entry(&one.environment).or_default();
                of_environment.push(found.reviewed.clone());
            }
        }
        if batch.is_empty() {
            return Err(CommandError::new("invalid_request", "nothing to approve"));
        }
        let mut remote = false;
        for (environment, commands) in &batch {
            self.usable(environment)?;
            remote |= self.is_remote(environment)?;
            let now = pending(&self.fleet, environment)?;
            let still = |c: &Reviewed| {
                let fingerprint = c.fingerprint();
                now.iter().any(|n| {
                    n.fingerprint == fingerprint && n.project == c.project && n.command == c.command
                })
            };
            if !commands.iter().all(still) {
                return Err(changed());
            }
        }
        let key = if remote {
            Some(self.operator_key(passphrase)?)
        } else {
            None
        };
        let mut done = Approved::default();
        for (environment, commands) in batch {
            let result = self.approve_on(environment, &commands, key.as_ref());
            // With the wrong passphrase, the next environments would refuse the same.
            if matches!(result, Err(Refused::Passphrase)) && done.approved.is_empty() {
                self.changed();
                return Err(Refused::Passphrase.into());
            }
            match result {
                Ok(()) => {
                    self.remember_approvals(environment, commands);
                    let these = chosen.iter().filter(|c| c.environment == environment);
                    done.approved.extend(these.cloned());
                }
                Err(refused) => done.failed.push(Failed {
                    environment: environment.into(),
                    error: refused.into(),
                }),
            }
        }
        self.changed();
        Ok(done)
    }

    fn approve_on(
        &self,
        environment: &str,
        commands: &[Reviewed],
        key: Option<&(Key, Unlock)>,
    ) -> Result<(), Refused> {
        let bare: Vec<Reviewed> = commands.iter().map(Reviewed::without_contents).collect();
        let args = Map::from_iter([
            ("fingerprint".to_string(), batch_fingerprint(&bare).into()),
            ("commands".to_string(), json!(bare)),
        ]);
        let remote = self
            .is_remote(environment)
            .map_err(|e| Refused::Problem(Problem::Unreachable(e.message.into())))?;
        let program = Program::Env;
        let answer = match key {
            Some((key, unlock)) if remote => {
                let command = "project.approve";
                self.fleet
                    .operator_call(environment, key, unlock, program, command, args)?
            }
            _ => self
                .fleet
                .call(environment, program, "project.approve", args)
                .map_err(Refused::Problem)?,
        };
        if answer.get("approved").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            let why = "the environment did not say that the commands are approved";
            Err(Refused::Problem(Problem::Unreachable(why.into())))
        }
    }

    fn remembered_approvals(&self, environment: &str) -> Result<Remembered, CommandError> {
        let saved = lock(&self.store).state(environment, Kind::Approved)?;
        Ok(saved.map(|s| s.value).unwrap_or_default())
    }

    /// To say what changed next time. It decides nothing: what cannot be kept is only shown
    /// whole again.
    fn remember_approvals(&self, environment: &str, commands: Vec<Reviewed>) {
        let mut all = self.remembered_approvals(environment).unwrap_or_default();
        all.extend(commands.into_iter().map(|c| (key_of(&c), c)));
        let store = lock(&self.store);
        if store
            .save_state(environment, Kind::Approved, now(), &all)
            .is_err()
        {
            for one in all.values_mut() {
                *one = one.without_contents();
            }
            let _ = store.save_state(environment, Kind::Approved, now(), &all);
        }
    }
}
