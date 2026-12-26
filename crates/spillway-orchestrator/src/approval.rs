//! Who approved the top level for a task. On a remote environment the operator account says it, in
//! its own folder ([`OperatorStore`]): the journal and the state belong to the agents' account and
//! approve nothing there. On a local one, everything is one account: the task names an approval of
//! the journal.

use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway_common::operator::OperatorStore;
use spillway_common::request::Request;
use spillway_log::event::Approval;
use spillway_log::fields;
use spillway_log::journal::new_id;

use crate::activation::after;
use crate::api::{optional, required};
use crate::error::Failure;
use crate::journal;
use crate::store::Store;
use crate::task::Task;

const FILE: &str = "levels.json";
const MAX_FILE_BYTES: u64 = 1 << 20;
const FORMAT: u32 = 1;
/// The oldest are forgotten: their tasks, if still open, ask again.
const KEPT: usize = 300;

/// The file of the operator account: one approval at most for a task of a repository.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Given {
    format: u32,
    approvals: Vec<Approval>,
}

fn parse(bytes: Option<&[u8]>) -> Result<Given, String> {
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

/// What an approval says, besides its task and repository.
pub(crate) struct Asked<'a> {
    pub level: u32,
    pub by: &'a str,
    pub reason: Option<&'a str>,
}

impl<'a> Asked<'a> {
    pub fn of(request: &'a Request) -> Result<Self, Failure> {
        let args = &request.args;
        let level = args
            .get("level")
            .and_then(Value::as_u64)
            .and_then(|l| u32::try_from(l).ok())
            .ok_or_else(|| Failure::invalid("`level` must be a whole number"))?;
        let by = required(args, "by")?;
        fields::approver(by)
            .and_then(|()| fields::secret_free("`by`", by))
            .map_err(Failure::invalid)?;
        let reason = optional(args, "reason")?;
        if let Some(reason) = reason {
            fields::reason(reason)
                .and_then(|()| fields::secret_free("`reason`", reason))
                .map_err(Failure::invalid)?;
        }
        Ok(Self { level, by, reason })
    }
}

/// The approval that counts now for this task of this repository. The inner error says why what
/// the operator account approved cannot be told: nothing is approved then.
pub(crate) fn of_task(
    store: &Store,
    journal: &Path,
    task: &Task,
    repo: &str,
) -> Result<Result<Option<Approval>, String>, Failure> {
    let Some(operator) = store.switches.operator() else {
        let Some(id) = &task.approval else {
            return Ok(Ok(None));
        };
        return journal::approval(journal, id, &task.id, repo)
            .map(Ok)
            .map_err(|why| Failure::new("journal_unavailable", why));
    };
    let projects = store.projects()?;
    let Some(project) = projects.get(&task.project) else {
        return Ok(Ok(None));
    };
    Ok(operator.and_then(|operator| {
        let given = parse(operator.read(FILE, MAX_FILE_BYTES)?.as_deref())?;
        // What was approved before the project came, or came back, does not count.
        Ok(given
            .approvals
            .into_iter()
            .find(|a| a.is_of(&task.id, repo) && after(&a.at, &project.assigned_at)))
    }))
}

/// Said with every approval: this account cannot tell whether it will ever serve.
const UNCHECKED: &str = "recorded, not checked: this account cannot see the tasks. If the task \
                         still waits for an approval after a minute, compare its id, its \
                         repository and the highest level of the matrix";

/// `task.approve` under the operator account. The state of the orchestrator is closed to it: the
/// request names the repository, and an unknown task approves nothing.
pub fn give(store: &OperatorStore, request: &Request, now: Timestamp) -> Result<Value, Failure> {
    request.allow_args(&["task", "repo", "level", "by", "reason"])?;
    let (task, repo) = (
        required(&request.args, "task")?,
        required(&request.args, "repo")?,
    );
    let asked = Asked::of(request)?;
    fields::task(task)
        .and_then(|()| fields::repo(repo))
        .and_then(|()| fields::level(asked.level))
        .map_err(Failure::invalid)?;
    let approval = Approval {
        id: new_id(now).map_err(Failure::runtime)?,
        at: journal::now_text(now),
        task: task.into(),
        repo: Some(repo.into()),
        level: asked.level,
        by: asked.by.into(),
        reason: asked.reason.map(String::from),
    };
    let answer = json!({ "approval": approval, "task": null, "note": UNCHECKED });
    store
        .update(FILE, MAX_FILE_BYTES, |bytes| {
            let mut given = parse(bytes.as_deref())?;
            given.format = FORMAT;
            given.approvals.retain(|a| !a.is_of(task, repo));
            given.approvals.push(approval);
            let excess = given.approvals.len().saturating_sub(KEPT);
            given.approvals.drain(..excess);
            serde_json::to_vec(&given).map_err(|e| e.to_string())
        })
        .map_err(Failure::runtime)?;
    Ok(answer)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use spillway_common::operator::OPERATOR_DIR;
    use spillway_common::request::Actor;

    use super::*;

    fn folder() -> (tempfile::TempDir, OperatorStore) {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(OPERATOR_DIR);
        fs::create_dir_all(&folder).unwrap();
        for folder in [&folder, folder.parent().unwrap()] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let owner = fs::metadata(root.path()).unwrap().uid();
        let store = OperatorStore::new(root.path(), owner);
        (root, store)
    }

    fn ask(store: &OperatorStore, changes: Value) -> Result<Value, Failure> {
        let mut args = json!({"task": "T1", "repo": "acme/demo", "level": 5, "by": "operator"});
        for (key, value) in changes.as_object().unwrap() {
            args[key] = value.clone();
        }
        let request = Request {
            command: "task.approve".into(),
            actor: Actor::Unknown,
            args: args.as_object().unwrap().clone(),
        };
        give(store, &request, "2026-12-26T10:00:00Z".parse().unwrap())
    }

    fn kept(store: &OperatorStore) -> Vec<Approval> {
        let bytes = store.read(FILE, MAX_FILE_BYTES).unwrap();
        parse(bytes.as_deref()).unwrap().approvals
    }

    #[test]
    fn the_last_approval_of_a_task_of_a_repository_replaces_the_one_before() {
        let (_root, store) = folder();
        let answer = ask(&store, json!({"reason": "critical"})).unwrap();
        assert!(answer["note"].as_str().unwrap().contains("not checked"));
        ask(&store, json!({"repo": "acme/other"})).unwrap();
        ask(&store, json!({"level": 4})).unwrap();
        let levels: Vec<_> = kept(&store)
            .into_iter()
            .map(|a| (a.repo.unwrap(), a.level))
            .collect();
        assert_eq!(
            levels,
            [("acme/other".to_string(), 5), ("acme/demo".to_string(), 4)]
        );
    }

    #[test]
    fn the_oldest_approvals_are_forgotten() {
        let (_root, store) = folder();
        let old = |n: usize| Approval {
            id: format!("a{n}"),
            at: "2026-12-25T10:00:00.000Z".into(),
            task: format!("old-{n}"),
            repo: Some("acme/demo".into()),
            level: 5,
            by: "operator".into(),
            reason: None,
        };
        let full = Given {
            format: FORMAT,
            approvals: (0..KEPT).map(old).collect(),
        };
        store
            .update(FILE, MAX_FILE_BYTES, |_| {
                Ok(serde_json::to_vec(&full).unwrap())
            })
            .unwrap();
        ask(&store, json!({})).unwrap();
        let kept = kept(&store);
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept[0].task, "old-1");
        assert_eq!(kept.last().unwrap().task, "T1");
    }

    #[test]
    fn a_request_that_is_not_valid_records_nothing() {
        let (_root, store) = folder();
        for changes in [
            json!({"task": "a b"}),
            json!({"task": null}),
            json!({"repo": "demo"}),
            json!({"repo": null}),
            json!({"level": 0}),
            json!({"level": "5"}),
            json!({"by": "a\nb"}),
            json!({"reason": "ghp_0123456789abcdefghijABCDEFGHIJ012345"}),
            json!({"more": 1}),
        ] {
            let refused = ask(&store, changes.clone()).unwrap_err();
            assert_eq!(refused.code, "invalid_request", "{changes}");
        }
        assert_eq!(store.read(FILE, MAX_FILE_BYTES), Ok(None));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_is_kept() {
        let (_root, store) = folder();
        for text in ["{", r#"{"format":2,"approvals":[]}"#] {
            store
                .update(FILE, MAX_FILE_BYTES, |_| Ok(text.into()))
                .unwrap();
            let bytes = store.read(FILE, MAX_FILE_BYTES).unwrap();
            assert!(parse(bytes.as_deref()).is_err(), "{text}");
            assert!(ask(&store, json!({})).is_err());
            assert_eq!(store.read(FILE, MAX_FILE_BYTES).unwrap(), bytes);
        }
    }
}
