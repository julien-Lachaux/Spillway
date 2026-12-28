//! A task and its states. Every change of state goes through [`Task::apply`].

use serde::{Deserialize, Serialize};

use crate::error::Failure;

/// Format of a task file.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Waiting,
    Running,
    Review,
    Done,
    Failed,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

impl State {
    pub const ALL: [Self; 5] = [
        Self::Waiting,
        Self::Running,
        Self::Review,
        Self::Done,
        Self::Failed,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Review => "review",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingReason {
    Approval,
    NoEnvironment,
    Limit,
    NoModel,
    Runner,
    Operator,
    EnvironmentUnreachable,
    Reviewer,
    Publication,
}

impl WaitingReason {
    /// The one state in which a task can wait for this.
    pub fn state(self) -> State {
        match self {
            Self::Approval
            | Self::NoEnvironment
            | Self::Limit
            | Self::NoModel
            | Self::Runner
            | Self::Operator => State::Waiting,
            Self::EnvironmentUnreachable => State::Running,
            Self::Reviewer | Self::Publication => State::Review,
        }
    }
}

/// What happens to a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Start,
    /// The work is finished and goes to review.
    Submit,
    /// Merged, or closed as done by the operator.
    Finish,
    /// Back to waiting, for a new attempt.
    Requeue,
    Fail(String),
    /// `task.retry`, the only way out of `failed`. The attempts are kept.
    Retry,
    /// The state stays; this is what it waits for.
    Wait(WaitingReason),
    /// The state stays; it waits for nothing any more.
    Proceed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub list: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Progress {
    pub percent: u8,
    pub done: Vec<String>,
    pub current: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub at: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub number: u32,
    pub agent: String,
    pub model: String,
    pub level: u32,
    pub tests: Option<String>,
    pub outcome: Option<String>,
    pub journal_id: Option<String>,
    /// A reviewer refused this work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    pub added: u64,
    pub removed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub files: Vec<File>,
    pub tests: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub reviewer: String,
    pub state: String,
    pub remarks: Vec<String>,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub format: u32,
    pub id: String,
    pub title: String,
    pub project: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub instructions: String,
    pub level: u32,
    pub agent: String,
    pub language: Option<String>,
    pub lane: String,
    pub state: State,
    pub waiting_reason: Option<WaitingReason>,
    pub error: Option<String>,
    pub model: Option<String>,
    /// A name, or `automatic`.
    pub environment: String,
    pub branch: Option<String>,
    pub workspace: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub progress: Progress,
    pub log: Vec<Entry>,
    pub result: Option<Outcome>,
    pub attempts: Vec<Attempt>,
    pub pull_request: Option<PullRequest>,
    pub card: Option<Card>,
    pub review: Option<Review>,
    /// Raised at each change: the scheduler changes only the task it looked at.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub revision: u64,
    /// The approval of the operator, in the journal. Not used where the operator account approves:
    /// see `approval`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    /// The session that runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<Active>,
    /// Attempts made before the last `task.retry`: the cap counts the later ones.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub retried_from: usize,
    /// Not looked at again before this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before: Option<String>,
    /// The review of the last attempt, while there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewing: Option<Reviewing>,
    /// The commit the reviewers accepted: what is published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<String>,
    /// What became of the workspace after the merge: `removed` or `kept`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<String>,
    /// The commit the tests passed on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tested: Option<String>,
    /// The end of the output of the last red run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_log: Vec<String>,
    /// The rule that created the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<RuleOrigin>,
    /// What an agent that changes nothing said at the end of its session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub report: Vec<String>,
}

/// Which pass of which rule a task comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleOrigin {
    pub name: String,
    pub pass: String,
    /// The commit of the event: where the branch of the task starts.
    pub commit: String,
}

/// One review: a session of each role in turn, on one commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewing {
    /// Which of the review roles is at it. Past the last one, the workspace is to be started again.
    pub step: usize,
    /// The model reviewing, while a session runs.
    pub model: Option<String>,
    pub started_at: Option<String>,
    /// What the verdict line must carry, chosen after the author's session ended.
    pub code: String,
    /// The commit the reviewer was given.
    pub commit: String,
    /// Sessions in a row that gave no verdict.
    pub silent: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Active {
    pub started_at: String,
    /// The branch the work is compared with.
    pub base: String,
    /// The session said done: the project's tests are what is left of the attempt.
    #[serde(default)]
    pub testing: Option<Testing>,
}

/// What is kept of the session while the tests run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Testing {
    /// `workspace.tests-start` was answered: ask how it goes.
    pub started: bool,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub result: Option<Outcome>,
}

impl Task {
    /// Started by a rule, for an agent that changes no file: what it says is the result. There is
    /// nothing to test, review or publish.
    pub fn only_reports(&self) -> bool {
        self.rule.is_some() && spillway_project::catalog::reports_only(&self.agent)
    }

    /// Move the task, or refuse with `invalid_state` and leave it as it was.
    pub fn apply(&mut self, change: Change) -> Result<(), Failure> {
        use State::{Done, Failed, Review, Running, Waiting};
        let next = match (&change, self.state) {
            (Change::Start, Waiting) => Running,
            (Change::Submit, Running) => Review,
            (Change::Finish, Review) => Done,
            (Change::Requeue, Running | Review) => Waiting,
            (Change::Fail(_), Waiting | Running | Review) => Failed,
            (Change::Retry, Failed) => Waiting,
            (Change::Wait(reason), state) if reason.state() == state => state,
            (Change::Proceed, state @ Running) => state,
            _ => {
                return Err(Failure::new(
                    "invalid_state",
                    format!("a task that is {} cannot do this", self.state.word()),
                ))
            }
        };
        self.state = next;
        self.waiting_reason = match change {
            Change::Wait(reason) => Some(reason),
            _ => None,
        };
        match change {
            Change::Fail(error) => self.error = Some(error),
            Change::Retry => self.error = None,
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Task {
    Task {
        format: FORMAT,
        id: "20261223T000000000Z-abc123".into(),
        title: "t".into(),
        project: "demo".into(),
        kind: "code".into(),
        instructions: "i".into(),
        level: 1,
        agent: "dev-back".into(),
        language: None,
        lane: "agent".into(),
        state: State::Waiting,
        waiting_reason: None,
        error: None,
        model: None,
        environment: "automatic".into(),
        branch: None,
        workspace: None,
        created_at: "2026-12-23T00:00:00Z".into(),
        started_at: None,
        progress: Progress::default(),
        log: Vec::new(),
        result: None,
        attempts: Vec::new(),
        pull_request: None,
        card: None,
        review: None,
        revision: 0,
        approval: None,
        active: None,
        retried_from: 0,
        not_before: None,
        reviewing: None,
        tested: None,
        accepted: None,
        removal: None,
        test_log: Vec::new(),
        rule: None,
        report: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transition_is_allowed_or_refused() {
        use State::{Done, Failed, Review, Running, Waiting};
        let changes = [
            (Change::Start, vec![(Waiting, Running)]),
            (Change::Submit, vec![(Running, Review)]),
            (Change::Finish, vec![(Review, Done)]),
            (Change::Requeue, vec![(Running, Waiting), (Review, Waiting)]),
            (
                Change::Fail("stopped".into()),
                vec![(Waiting, Failed), (Running, Failed), (Review, Failed)],
            ),
            (Change::Retry, vec![(Failed, Waiting)]),
        ];
        for (change, allowed) in changes {
            for from in State::ALL {
                let mut task = sample();
                task.state = from;
                let before = task.clone();
                let result = task.apply(change.clone());
                match allowed.iter().find(|(f, _)| *f == from) {
                    Some((_, to)) => {
                        assert_eq!(result, Ok(()), "{change:?} from {from:?}");
                        assert_eq!(task.state, *to);
                    }
                    None => {
                        assert_eq!(result.unwrap_err().code, "invalid_state");
                        assert_eq!(task, before, "{change:?} from {from:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_waiting_reason_belongs_to_one_state_and_ends_with_it() {
        let mut task = sample();
        assert!(task
            .apply(Change::Wait(WaitingReason::Publication))
            .is_err());
        task.apply(Change::Wait(WaitingReason::Approval)).unwrap();
        assert_eq!(task.waiting_reason, Some(WaitingReason::Approval));
        task.apply(Change::Start).unwrap();
        assert_eq!(task.waiting_reason, None);
        task.apply(Change::Wait(WaitingReason::EnvironmentUnreachable))
            .unwrap();
        task.apply(Change::Fail("x".into())).unwrap();
        assert_eq!(
            (task.waiting_reason, task.error.as_deref()),
            (None, Some("x"))
        );
        task.apply(Change::Retry).unwrap();
        assert_eq!(task.error, None);
    }

    #[test]
    fn a_task_is_written_with_the_names_of_the_spec() {
        let value = serde_json::to_value(sample()).unwrap();
        assert_eq!(value["type"], "code");
        assert_eq!(value["state"], "waiting");
        assert_eq!(serde_json::from_value::<Task>(value).unwrap(), sample());
    }
}
