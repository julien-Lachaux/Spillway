//! The lines of the journal: one JSON object per event, with the format version `v`.

use serde::{Deserialize, Serialize};

use crate::fields;

/// Version of the line format.
pub const FORMAT: u64 = 1;

/// A number of tokens, or `"unknown"` when the runner does not report it (never 0 for that).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Tokens {
    Count(u64),
    Unknown(Unknown),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unknown {
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub id: String,
    pub at: String,
    pub task: String,
    pub repo: String,
    /// The project, as the matrix names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub level: u32,
    pub model: String,
    pub agent: String,
    pub language: String,
    pub lane: String,
    pub picked_by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalated_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    /// The attempt.
    pub id: String,
    pub at: String,
    pub outcome: String,
    pub tests_first_pass: bool,
    pub attempts: u64,
    pub escalated: bool,
    pub tokens_in: Tokens,
    pub tokens_out: Tokens,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// The attempt.
    pub id: String,
    pub at: String,
    pub verdict: String,
    pub reviewer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// The approval.
    pub id: String,
    pub at: String,
    pub task: String,
    /// The repository of the task, `owner/repo`. Absent from approvals recorded before it was
    /// part of them: those are read, and approve nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub level: u32,
    pub by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    Start(Start),
    Finish(Finish),
    Review(Review),
    Approve(Approval),
}

impl Approval {
    /// Whether this is an approval of the task of this repository. One without a repository is
    /// of none.
    pub fn is_of(&self, task: &str, repo: &str) -> bool {
        self.task == task && self.repo.as_deref() == Some(repo)
    }

    /// What to tell who gives an approval recorded without a repository.
    pub fn without_repo_advice(&self, repo: &str) -> String {
        format!(
            "this approval names no repository and approves nothing: the operator records it \
             again with 'spillway-log approve --task {} --repo {repo} --level {} --by <who>'",
            self.task, self.level
        )
    }
}

#[derive(Serialize)]
struct Line<'a> {
    v: u64,
    #[serde(flatten)]
    event: &'a Event,
}

/// The instant of an `at` field.
pub fn instant(at: &str) -> Result<jiff::Timestamp, String> {
    at.parse()
        .map_err(|_| "`at` is not a timestamp".to_string())
}

impl Event {
    /// The line to append, with its final newline.
    pub fn to_line(&self) -> Result<String, serde_json::Error> {
        let mut line = serde_json::to_string(&Line {
            v: FORMAT,
            event: self,
        })?;
        line.push('\n');
        Ok(line)
    }

    /// Read one line. The reason of a refusal never holds any content of the line.
    pub fn from_line(line: &[u8]) -> Result<Self, String> {
        let value: serde_json::Value =
            serde_json::from_slice(line).map_err(|_| "not valid JSON".to_string())?;
        if value.get("v").and_then(serde_json::Value::as_u64) != Some(FORMAT) {
            return Err(format!("not format version {FORMAT}"));
        }
        let event: Event =
            serde_json::from_value(value).map_err(|_| "not an event of this format".to_string())?;
        event.validate()?;
        Ok(event)
    }

    /// The rules that need no other line.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Event::Start(s) => {
                fields::id(&s.id)?;
                instant(&s.at)?;
                fields::task(&s.task)?;
                fields::repo(&s.repo)?;
                s.project.as_deref().map_or(Ok(()), fields::project)?;
                fields::one_of("--type", &s.kind, &fields::TYPES)?;
                fields::level(s.level)?;
                fields::model(&s.model)?;
                fields::one_of("--agent", &s.agent, &fields::AGENTS)?;
                fields::language(&s.language)?;
                fields::one_of("--lane", &s.lane, &fields::LANES)?;
                fields::one_of("--picked-by", &s.picked_by, &fields::PICKED_BY)?;
                s.escalated_from.as_deref().map_or(Ok(()), fields::id)?;
                s.approval.as_deref().map_or(Ok(()), fields::id)
            }
            Event::Finish(f) => {
                fields::id(&f.id)?;
                instant(&f.at)?;
                fields::one_of("--outcome", &f.outcome, &fields::OUTCOMES)?;
                if f.attempts > fields::MAX_ATTEMPTS {
                    return Err(format!("--attempts is at most {}", fields::MAX_ATTEMPTS));
                }
                for tokens in [f.tokens_in, f.tokens_out] {
                    if matches!(tokens, Tokens::Count(n) if n > fields::MAX_TOKENS) {
                        return Err(format!("a token count is at most {}", fields::MAX_TOKENS));
                    }
                }
                Ok(())
            }
            Event::Review(r) => {
                fields::id(&r.id)?;
                instant(&r.at)?;
                fields::one_of("--verdict", &r.verdict, &fields::VERDICTS)?;
                fields::reviewer(&r.reviewer)
            }
            Event::Approve(a) => {
                fields::id(&a.id)?;
                instant(&a.at)?;
                fields::task(&a.task)?;
                a.repo.as_deref().map_or(Ok(()), fields::repo)?;
                fields::level(a.level)?;
                fields::approver(&a.by)?;
                a.reason.as_deref().map_or(Ok(()), fields::reason)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_and_carries_its_version() {
        let event = Event::Finish(Finish {
            id: "a-1".into(),
            at: "2026-12-22T10:00:00.000Z".into(),
            outcome: "done".into(),
            tests_first_pass: true,
            attempts: 1,
            escalated: false,
            tokens_in: Tokens::Count(12),
            tokens_out: Tokens::Unknown(Unknown::Unknown),
        });
        let line = event.to_line().unwrap();
        assert!(line.starts_with(r#"{"v":1,"event":"finish","#), "{line}");
        assert!(line.contains(r#""tokens_out":"unknown""#), "{line}");
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(Event::from_line(line.trim_end().as_bytes()), Ok(event));
    }

    #[test]
    fn a_bad_line_is_refused_without_repeating_it() {
        for line in [
            "secret",
            r#"{"v":2,"event":"review","secret":1}"#,
            r#"{"v":1,"event":"secret"}"#,
            r#"{"v":1,"event":"review","id":"a","at":"2026-12-22T10:00:00Z","verdict":"secret","reviewer":"operator"}"#,
        ] {
            let why = Event::from_line(line.as_bytes()).unwrap_err();
            assert!(!why.contains("secret"), "{why}");
        }
    }
}
