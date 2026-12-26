//! Which rules are enabled. On a remote environment the operator account says it, in its own
//! folder ([`OperatorStore`]): the state of the orchestrator belongs to the agents' account, and
//! can only turn a rule off. On a local one, everything is one account and the state says it all.

use std::collections::BTreeMap;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway_common::contract::is_dns_label;
use spillway_common::operator::OperatorStore;
use spillway_common::request::Request;
use spillway_routing::is_project_id;

use crate::api::{flag, required};
use crate::error::Failure;

const FILE: &str = "rules.json";
const MAX_FILE_BYTES: u64 = 1 << 20;
const FORMAT: u32 = 1;
const MAX_RULE_CHARS: usize = 100;

/// Rule, then environment, then a time.
pub type Times = BTreeMap<String, BTreeMap<String, String>>;

/// Who says which rules are enabled.
pub enum Switches {
    /// The state of the orchestrator: the actor is declared.
    Declared,
    /// The operator account, or why it cannot: nothing is enabled then.
    Operator(Result<OperatorStore, String>),
}

/// The file of the operator account.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Given {
    format: u32,
    /// By project, since when each rule is enabled.
    projects: BTreeMap<String, Times>,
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

/// Whether `time` comes after `other`. What is not a time never does.
pub(crate) fn after(time: &str, other: &str) -> bool {
    match (time.parse::<Timestamp>(), other.parse::<Timestamp>()) {
        (Ok(time), Ok(other)) => time > other,
        _ => false,
    }
}

impl Switches {
    pub fn of_machine(root: &Path) -> Self {
        OperatorStore::of_machine(root).map_or(Self::Declared, Self::Operator)
    }

    pub fn by_operator_account(&self) -> bool {
        matches!(self, Self::Operator(_))
    }

    /// The folder of the operator account, where it decides, or why it cannot be used.
    pub fn operator(&self) -> Option<Result<&OperatorStore, String>> {
        match self {
            Self::Declared => None,
            Self::Operator(store) => Some(store.as_ref().map_err(Clone::clone)),
        }
    }

    /// What the operator account enabled for a project since `assigned_at`, without what was
    /// turned off later from the agents' account. `None`: only the state says it.
    pub fn enabled(
        &self,
        project: &str,
        assigned_at: Option<&str>,
        turned_off: &Times,
    ) -> Option<Result<Times, String>> {
        Some(self.operator()?.and_then(|store| {
            let mut given = parse(store.read(FILE, MAX_FILE_BYTES)?.as_deref())?;
            let mut rules = given.projects.remove(project).unwrap_or_default();
            let Some(assigned_at) = assigned_at else {
                return Ok(Times::new());
            };
            for (rule, on) in &mut rules {
                let off = turned_off.get(rule);
                on.retain(|environment, since| {
                    let off = off.and_then(|off| off.get(environment));
                    after(since, assigned_at) && off.is_none_or(|off| after(since, off))
                });
            }
            rules.retain(|_, on| !on.is_empty());
            Ok(rules)
        }))
    }

    /// The folder to write in, for a process of the operator account.
    pub fn owned_by(&self, uid: u32) -> Option<&OperatorStore> {
        match self {
            Self::Operator(Ok(store)) if store.owner() == uid => Some(store),
            _ => None,
        }
    }
}

/// Said with every rule enabled here: this account cannot tell whether it will ever start.
const UNCHECKED: &str = "recorded, not checked: this account cannot see the rules or the runners. \
                         If rule.list, under the agents' account, does not show the rule enabled on \
                         this environment, it never starts";

/// `rule.enable` under the operator account. The state of the orchestrator is closed to it: the
/// names are not checked against the rules, and an unknown one enables nothing.
pub fn set(store: &OperatorStore, request: &Request, now: Timestamp) -> Result<Value, Failure> {
    request.allow_args(&["project", "rule", "environment", "enabled"])?;
    let args = &request.args;
    let enabled = flag(args, "enabled")?;
    let (project, rule, environment) = (
        required(args, "project")?,
        required(args, "rule")?,
        required(args, "environment")?,
    );
    let plain = |c: char| c.is_ascii_graphic();
    if !is_project_id(project)
        || !is_dns_label(environment)
        || rule.is_empty()
        || rule.len() > MAX_RULE_CHARS
        || !rule.chars().all(plain)
    {
        return Err(Failure::invalid(
            "`project`, `rule` or `environment` is not a name",
        ));
    }
    store
        .update(FILE, MAX_FILE_BYTES, |bytes| {
            let mut given = parse(bytes.as_deref())?;
            given.format = FORMAT;
            let rules = given.projects.entry(project.into()).or_default();
            let on = rules.entry(rule.into()).or_default();
            if enabled {
                // A new time each time: the agents' account may have turned it off meanwhile.
                on.insert(environment.into(), now.to_string());
            } else {
                on.remove(environment);
            }
            rules.retain(|_, on| !on.is_empty());
            given.projects.retain(|_, rules| !rules.is_empty());
            serde_json::to_vec(&given).map_err(|e| e.to_string())
        })
        .map_err(Failure::runtime)?;
    let mut answer = json!({
        "project": project, "name": rule, "environment": environment, "enabled": enabled,
        "rule": null,
    });
    if enabled {
        answer["note"] = json!(UNCHECKED);
    }
    Ok(answer)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use spillway_common::operator::OPERATOR_DIR;

    use super::*;

    struct Folder(tempfile::TempDir);

    impl Folder {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let folder = root.path().join(OPERATOR_DIR);
            fs::create_dir_all(&folder).unwrap();
            for folder in [&folder, folder.parent().unwrap()] {
                fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
            }
            Self(root)
        }

        fn store(&self) -> OperatorStore {
            let owner = fs::metadata(self.0.path()).unwrap().uid();
            OperatorStore::new(self.0.path(), owner)
        }

        fn file(&self) -> std::path::PathBuf {
            self.0.path().join(OPERATOR_DIR).join(FILE)
        }

        fn set(&self, rule: &str, enabled: bool, at: &str) -> Result<Value, Failure> {
            let args = json!({"project": "demo", "rule": rule, "environment": "one",
                              "enabled": enabled});
            let request = Request {
                command: "rule.enable".into(),
                actor: spillway_common::request::Actor::Unknown,
                args: args.as_object().unwrap().clone(),
            };
            set(&self.store(), &request, at.parse().unwrap())
        }

        fn enabled(&self, off: &Times) -> Result<Times, String> {
            Switches::Operator(Ok(self.store()))
                .enabled("demo", Some("2026-12-26T09:00:00Z"), off)
                .unwrap()
        }
    }

    fn times(rule: &str, at: &str) -> Times {
        [(rule.into(), [("one".into(), at.into())].into())].into()
    }

    #[test]
    fn what_the_operator_enabled_is_read_back_until_it_is_turned_off() {
        let f = Folder::new();
        assert_eq!(f.enabled(&Times::new()), Ok(Times::new()));
        let answer = f.set("scan", true, "2026-12-26T10:00:00Z").unwrap();
        assert!(answer["note"].as_str().unwrap().contains("rule.list"));
        let on = times("scan", "2026-12-26T10:00:00Z");
        assert_eq!(f.enabled(&Times::new()), Ok(on.clone()));
        // Turned off from the agents' account: only a later choice of the operator counts.
        let off = times("scan", "2026-12-26T10:00:01Z");
        assert_eq!(f.enabled(&off), Ok(Times::new()));
        assert_eq!(f.enabled(&times("other", "2026-12-26T11:00:00Z")), Ok(on));
        f.set("scan", true, "2026-12-26T10:00:02Z").unwrap();
        assert_eq!(f.enabled(&off).unwrap().len(), 1);
        let answer = f.set("scan", false, "2026-12-26T10:00:03Z").unwrap();
        assert!(answer.get("note").is_none());
        assert_eq!(f.enabled(&Times::new()), Ok(Times::new()));
    }

    #[test]
    fn what_was_enabled_before_the_project_came_does_not_count() {
        let f = Folder::new();
        f.set("scan", true, "2026-12-26T08:00:00Z").unwrap();
        assert_eq!(f.enabled(&Times::new()), Ok(Times::new()));
        let switches = Switches::Operator(Ok(f.store()));
        let unassigned = switches.enabled("demo", None, &Times::new()).unwrap();
        assert_eq!(unassigned, Ok(Times::new()));
    }

    #[test]
    fn a_file_that_cannot_be_trusted_or_read_enables_nothing() {
        let f = Folder::new();
        f.set("scan", true, "2026-12-26T10:00:00Z").unwrap();
        let good = fs::read_to_string(f.file()).unwrap();
        for text in ["{", &good.replace("\"format\":1", "\"format\":2")] {
            fs::write(f.file(), text).unwrap();
            assert!(f.enabled(&Times::new()).is_err(), "{text}");
            assert!(f.set("scan", true, "2026-12-26T11:00:00Z").is_err());
        }
        // A time that is not one is never after another.
        fs::write(f.file(), good.replace("2026-12-26T10", "soon")).unwrap();
        assert_eq!(f.enabled(&Times::new()), Ok(Times::new()));
        fs::write(f.file(), &good).unwrap();
        fs::set_permissions(f.file(), fs::Permissions::from_mode(0o666)).unwrap();
        assert!(f.enabled(&Times::new()).is_err());
    }

    #[test]
    fn names_are_checked_and_a_local_environment_keeps_its_own_switches() {
        let f = Folder::new();
        for rule in ["", "a b", "a\nb", &"a".repeat(101)] {
            let refused = f.set(rule, true, "2026-12-26T10:00:00Z").unwrap_err();
            assert_eq!(refused.code, "invalid_request");
        }
        assert!(!f.file().exists());
        let local = Switches::of_machine(f.0.path());
        assert!(!local.by_operator_account());
        assert!(local.enabled("demo", None, &Times::new()).is_none());
    }
}
