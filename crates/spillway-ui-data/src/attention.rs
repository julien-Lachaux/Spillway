//! What waits for the operator, and the identifiers of the notifications
//! (`specs/spec-ui-data.md`). Current measures and states are only judged on a reachable
//! environment: a silent one raises nothing but its status.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use spillway_common::approval::hex;
use spillway_common::environment::{CheckId, Role, UpdateState};
use spillway_common::workspace::WorkspaceState;

use crate::snapshot::{Snapshot, Status};
use crate::{Error, Store};

/// What is judged of a task of an orchestrator (`task.list`); the rest is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub state: String,
    pub waiting_reason: Option<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub pull_request: Option<PullRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub state: String,
}

/// A task and the environment of the orchestrator that manages it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Tracked {
    pub orchestrator: String,
    pub task: Task,
}

/// Longest part of an identifier taken from what an environment says.
const MAX_PART_BYTES: usize = 64;

/// Resource alert thresholds, in percent (2026-12-19): client configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thresholds {
    pub cpu: u64,
    pub memory: u64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            cpu: 85,
            memory: 85,
        }
    }
}

/// The thresholds one environment has of its own; what is not given follows the global one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Override {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<u64>,
}

/// By environment name.
pub type Overrides = BTreeMap<String, Override>;

impl Thresholds {
    fn with(self, own: Option<&Override>) -> Self {
        Self {
            cpu: own.and_then(|o| o.cpu).unwrap_or(self.cpu),
            memory: own.and_then(|o| o.memory).unwrap_or(self.memory),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Danger,
    Warning,
}

/// One command to approve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub project: String,
    pub command: String,
    /// Another content is another command. For the alerts: the view asks `approvals`.
    #[serde(skip)]
    pub fingerprint: String,
}

impl Waiting {
    /// What an approval is given for: the fingerprint alone is the same in two projects made from
    /// one template.
    pub(crate) fn key(&self) -> String {
        format!("{}/{}/{}", self.project, self.command, self.fingerprint)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum What {
    Status {
        status: Status,
        reason: Option<String>,
        code: Option<String>,
    },
    Limit {
        used: usize,
        limit: u32,
    },
    Cpu {
        value: u64,
        threshold: u64,
    },
    Memory {
        value: u64,
        threshold: u64,
    },
    WorkspaceFailed {
        slug: String,
        /// Of the contract: the view has words for each.
        code: Option<String>,
        message: Option<String>,
    },
    WorkspaceContainers {
        slug: String,
    },
    Check {
        check: CheckId,
        message: String,
    },
    Warning {
        code: String,
        message: String,
    },
    Update {
        version: String,
        message: Option<String>,
    },
    TaskFailed {
        task: String,
        title: String,
        error: Option<String>,
    },
    /// It waits for the approval or the decision of the operator.
    TaskApproval {
        task: String,
        title: String,
    },
    TaskReview {
        task: String,
        title: String,
    },
    /// Accepted by its reviewers, and only on the environment that made it.
    TaskPublish {
        task: String,
        title: String,
        project: String,
    },
    /// Its pull request was closed without merge: only the operator knows what that means.
    TaskDecide {
        task: String,
        title: String,
        project: String,
        number: u64,
    },
    KeyRevoked {
        project: String,
    },
    /// Commands wait for the approval of the operator.
    Commands {
        commands: Vec<Waiting>,
    },
    /// Rulesets of its repository that do not protect as the project expects.
    GithubRules {
        project: String,
        rules: Vec<RuleToFix>,
    },
}

/// A ruleset to correct on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleToFix {
    pub name: String,
    /// `off`, `missing` or `gap`.
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// `<environment>/<kind>/<object>/<occurrence>`.
    pub id: String,
    pub severity: Severity,
    /// The name, or the address when there is none.
    pub environment: String,
    /// The environment has a name: it has a screen.
    pub named: bool,
    /// When the workstation first saw it: the occurrence of the identifier.
    pub since: String,
    /// The operator marked this occurrence as read.
    pub read: bool,
    #[serde(flatten)]
    pub what: What,
}

/// When each condition that still holds was first seen, by `<environment>/<kind>/<object>`.
pub type Onsets = BTreeMap<String, String>;

pub(crate) fn part(text: &str) -> String {
    let mut kept = String::new();
    for c in text.chars().filter(|c| !c.is_control() && *c != '/') {
        if kept.len() + c.len_utf8() > MAX_PART_BYTES {
            break;
        }
        kept.push(c);
    }
    kept
}

fn percent(used: u64, total: u64) -> u64 {
    if total == 0 {
        return 0;
    }
    (used as f64 / total as f64 * 100.0).round() as u64
}

struct Found {
    kind: &'static str,
    object: String,
    severity: Severity,
    what: What,
}

fn found(kind: &'static str, object: &str, severity: Severity, what: What) -> Found {
    Found {
        kind,
        object: part(object),
        severity,
        what,
    }
}

fn of(environment: &Snapshot, thresholds: Thresholds) -> Vec<Found> {
    use Severity::{Danger, Warning};
    if environment.status == Status::Absent {
        return Vec::new();
    }
    if environment.status != Status::Ok {
        let severity = if environment.status == Status::Unconfirmed {
            Warning
        } else {
            Danger
        };
        let what = What::Status {
            status: environment.status,
            reason: environment.reason.clone(),
            code: environment.code.clone(),
        };
        return vec![found("status", "-", severity, what)];
    }
    let mut all = Vec::new();
    let info = environment.info.as_ref();
    if let (Some(info), Some(workspaces)) = (info, &environment.workspaces) {
        let limit = info.limits.max_workspaces;
        if environment.has_role(Role::Dev) && workspaces.len() >= limit as usize {
            let what = What::Limit {
                used: workspaces.len(),
                limit,
            };
            all.push(found("limit", "-", Warning, what));
        }
    }
    if let Some(stats) = &environment.stats {
        let severity = |value: u64| if value >= 100 { Danger } else { Warning };
        let value = stats.cpu_percent.round() as u64;
        if value >= thresholds.cpu {
            let what = What::Cpu {
                value,
                threshold: thresholds.cpu,
            };
            all.push(found("cpu", "-", severity(value), what));
        }
        let value = percent(stats.mem_used_bytes, stats.mem_total_bytes);
        if value >= thresholds.memory {
            let what = What::Memory {
                value,
                threshold: thresholds.memory,
            };
            all.push(found("memory", "-", severity(value), what));
        }
    }
    for workspace in environment.workspaces.iter().flatten() {
        let slug = workspace.slug.clone();
        if workspace.state == WorkspaceState::Failed {
            let what = What::WorkspaceFailed {
                slug: slug.clone(),
                code: workspace.error.as_ref().map(|e| e.code.as_str().into()),
                message: workspace.error.as_ref().map(|e| e.message.clone()),
            };
            all.push(found("workspace-failed", &slug, Danger, what));
        }
        if !workspace.warnings.is_empty() {
            let what = What::WorkspaceContainers { slug: slug.clone() };
            all.push(found("workspace-containers", &slug, Warning, what));
        }
    }
    for project in &environment.revoked_keys {
        let what = What::KeyRevoked {
            project: project.clone(),
        };
        all.push(found("key", project, Warning, what));
    }
    if let Some(waiting) = environment.approvals.as_ref().filter(|a| !a.is_empty()) {
        let commands: Vec<Waiting> = waiting
            .iter()
            .map(|a| Waiting {
                project: a.project.clone(),
                command: a.command.clone(),
                fingerprint: a.fingerprint.clone(),
            })
            .collect();
        // Another command, or another content, is another notification.
        let mut keys: Vec<String> = commands.iter().map(Waiting::key).collect();
        keys.sort_unstable();
        let object = hex(keys.join("\n").as_bytes());
        let what = What::Commands { commands };
        all.push(found("commands", &object[..16], Warning, what));
    }
    for check in environment.checks.iter().flatten().filter(|c| !c.ok) {
        let id = serde_json::to_value(check.id).unwrap_or_default();
        let what = What::Check {
            check: check.id,
            message: check.message.clone(),
        };
        all.push(found("check", id.as_str().unwrap_or("-"), Danger, what));
    }
    for warning in info.iter().flat_map(|i| &i.warnings) {
        let what = What::Warning {
            code: warning.code.clone(),
            message: warning.message.clone(),
        };
        all.push(found("warning", &warning.code, Warning, what));
    }
    if let Some(update) = info.and_then(|i| i.update.as_ref()) {
        if matches!(update.state, UpdateState::Refused | UpdateState::Failed) {
            let what = What::Update {
                version: update.version.clone(),
                message: update.message.clone(),
            };
            all.push(found("update", &update.version, Warning, what));
        }
    }
    all
}

fn of_task(task: &Task) -> Option<Found> {
    use Severity::{Danger, Warning};
    let (id, title) = (task.id.clone(), task.title.clone());
    let waits_for_operator = matches!(
        task.waiting_reason.as_deref(),
        Some("approval" | "operator")
    );
    let (kind, severity, what) = match task.state.as_str() {
        "failed" => (
            "task-failed",
            Danger,
            What::TaskFailed {
                task: id,
                title,
                error: task.error.clone(),
            },
        ),
        "waiting" if waits_for_operator => (
            "task-approval",
            Warning,
            What::TaskApproval { task: id, title },
        ),
        "review" if task.waiting_reason.as_deref() == Some("publication") => {
            let project = task.project.clone();
            match &task.pull_request {
                None => {
                    let what = What::TaskPublish {
                        task: id,
                        title,
                        project,
                    };
                    ("task-publish", Warning, what)
                }
                Some(closed) if closed.state == "closed" => {
                    let what = What::TaskDecide {
                        task: id,
                        title,
                        project,
                        number: closed.number,
                    };
                    ("task-decide", Warning, what)
                }
                // Open: it is read and merged on GitHub.
                Some(_) => return None,
            }
        }
        "review" => ("task-review", Warning, What::TaskReview { task: id, title }),
        _ => return None,
    };
    Some(found(kind, &task.id, severity, what))
}

/// The issues of every environment, the most severe first. `onsets` is what the previous
/// computation left: conditions that ended are dropped from it, new ones are added with `now`,
/// and what a silent environment had raised is kept.
pub fn attention(
    environments: &[Snapshot],
    tasks: &[Tracked],
    thresholds: Thresholds,
    onsets: &mut Onsets,
    now: &str,
) -> Vec<Issue> {
    let own = Overrides::new();
    attention_with(environments, tasks, thresholds, &own, onsets, now)
}

/// [`attention`], with the thresholds some environments have of their own.
pub fn attention_with(
    environments: &[Snapshot],
    tasks: &[Tracked],
    thresholds: Thresholds,
    overrides: &Overrides,
    onsets: &mut Onsets,
    now: &str,
) -> Vec<Issue> {
    let mut next = Onsets::new();
    let mut issues = Vec::new();
    for environment in environments {
        let label = part(environment.label());
        // What could not be judged is not over: its occurrence is kept.
        let unjudged: &[&str] = match (&environment.status, &environment.checks) {
            (Status::Ok, checks) => match (checks, &environment.stats) {
                (None, None) => &["check/", "cpu/", "memory/"],
                (None, Some(_)) => &["check/"],
                (Some(_), None) => &["cpu/", "memory/"],
                (Some(_), Some(_)) => &[],
            },
            _ => &[""],
        };
        let prefix = format!("{label}/");
        let kept = onsets.iter().filter(|(key, _)| {
            key.strip_prefix(&prefix).is_some_and(|rest| {
                !rest.starts_with("status/") && unjudged.iter().any(|u| rest.starts_with(u))
            })
        });
        next.extend(kept.map(|(k, v)| (k.clone(), v.clone())));
        // Which clones exist is not known: nor whether their keys are still refused.
        let unknown = [
            ("key", environment.repositories.is_none()),
            ("commands", environment.approvals.is_none()),
        ];
        for (kind, _) in unknown
            .iter()
            .filter(|(_, u)| *u && environment.status == Status::Ok)
        {
            let of_kind = format!("{prefix}{kind}/");
            let kept = onsets.iter().filter(|(key, _)| key.starts_with(&of_kind));
            next.extend(kept.map(|(k, v)| (k.clone(), v.clone())));
        }
        let of_its_own = environment.name.as_deref().and_then(|n| overrides.get(n));
        let mut all = of(environment, thresholds.with(of_its_own));
        if environment.status == Status::Ok {
            let own = tasks
                .iter()
                .filter(|t| environment.name.as_deref() == Some(t.orchestrator.as_str()));
            all.extend(own.filter_map(|t| of_task(&t.task)));
        }
        for one in all {
            let key = format!("{label}/{}/{}", one.kind, one.object);
            let since = onsets.get(&key).map_or(now, String::as_str).to_string();
            issues.push(Issue {
                id: format!("{key}/{since}"),
                severity: one.severity,
                environment: environment.label().into(),
                named: environment.name.is_some(),
                since: since.clone(),
                read: false,
                what: one.what,
            });
            next.insert(key, since);
        }
    }
    *onsets = next;
    // The sort keeps the order of the environments otherwise.
    issues.sort_by_key(|i| i.severity != Severity::Danger);
    issues
}

/// Stands for the environment of what is wrong on GitHub: no environment can have this name.
const GITHUB: &str = "GitHub";

/// The issues of the repositories themselves, by project, from what was last read on GitHub. A
/// ruleset that protects nothing is dangerous, one that differs is a warning. `before` and `onsets`
/// are the occurrences known before and after, as in [`attention`].
pub fn attention_github(
    projects: &[(String, Vec<RuleToFix>)],
    before: &Onsets,
    onsets: &mut Onsets,
    now: &str,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    for (project, rules) in projects.iter().filter(|(_, rules)| !rules.is_empty()) {
        // The slash of a group is lost in an identifier: another separator keeps projects apart.
        let key = format!("{GITHUB}/rules/{}", part(&project.replace('/', ":")));
        let since = before.get(&key).map_or(now, String::as_str).to_string();
        issues.push(Issue {
            id: format!("{key}/{since}"),
            severity: if rules.iter().all(|r| r.state == "gap") {
                Severity::Warning
            } else {
                Severity::Danger
            },
            environment: GITHUB.into(),
            named: false,
            since: since.clone(),
            read: false,
            what: What::GithubRules {
                project: project.clone(),
                rules: rules.clone(),
            },
        });
        onsets.insert(key, since);
    }
    issues
}

/// Say which issues the operator has already read.
pub fn set_read(issues: &mut [Issue], store: &Store) -> Result<(), Error> {
    for issue in issues {
        issue.read = store.is_read(&issue.id)?;
    }
    Ok(())
}
