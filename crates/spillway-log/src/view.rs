//! Attempts rebuilt from the events, and how they are printed. Everything read from the journal
//! is escaped: another process of the account may have written it.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::event::{self, Event, Finish, Review, Start, Tokens};
use crate::fields::is_unsafe_char;
use crate::journal::Content;

#[derive(Debug, Serialize)]
pub struct Attempt {
    #[serde(flatten)]
    pub start: Start,
    pub finish: Option<Finish>,
    /// Every review round, in order: the last verdict counts.
    pub reviews: Vec<Review>,
    pub verdict: Option<String>,
    pub duration_seconds: Option<i64>,
}

/// The attempts by identifier, which is also the order of their start. A line that contradicts
/// an earlier one is added to `content.skipped`.
pub fn attempts(content: &mut Content) -> BTreeMap<String, Attempt> {
    let mut all: BTreeMap<String, Attempt> = BTreeMap::new();
    // Starts first: merged journals need not be in order.
    for (number, event) in &content.events {
        if let Event::Start(start) = event {
            if all.contains_key(&start.id) {
                content
                    .skipped
                    .push((*number, "second start of an attempt".into()));
                continue;
            }
            let attempt = Attempt {
                start: start.clone(),
                finish: None,
                reviews: Vec::new(),
                verdict: None,
                duration_seconds: None,
            };
            all.insert(start.id.clone(), attempt);
        }
    }
    for (number, event) in &content.events {
        let refused = match event {
            Event::Finish(finish) => match all.get_mut(&finish.id) {
                None => Some("finish of an unknown attempt"),
                Some(a) if a.finish.is_some() => Some("second finish of an attempt"),
                Some(a) => {
                    a.duration_seconds = duration(&a.start.at, &finish.at);
                    a.finish = Some(finish.clone());
                    None
                }
            },
            Event::Review(review) => match all.get_mut(&review.id) {
                None => Some("review of an unknown attempt"),
                Some(a) => {
                    a.verdict = Some(review.verdict.clone());
                    a.reviews.push(review.clone());
                    None
                }
            },
            Event::Start(_) | Event::Approve(_) => None,
        };
        if let Some(why) = refused {
            content.skipped.push((*number, why.into()));
        }
    }
    content.skipped.sort_by_key(|(number, _)| *number);
    all
}

/// Whole seconds; `None` if the clock went back.
fn duration(from: &str, to: &str) -> Option<i64> {
    let (from, to) = (event::instant(from).ok()?, event::instant(to).ok()?);
    Some(to.duration_since(from).as_secs()).filter(|secs| *secs >= 0)
}

/// Visible form of the characters that could rewrite a terminal.
pub fn escape(text: &str) -> String {
    text.chars()
        .map(|c| {
            if is_unsafe_char(c) {
                c.escape_unicode().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// JSON on one line. serde_json escapes the ASCII controls only; the other unsafe characters can
/// only be inside a string, where `\uXXXX` means the same.
pub fn json(value: &impl Serialize) -> Result<String, serde_json::Error> {
    let mut out = String::new();
    for c in serde_json::to_string(value)?.chars() {
        if is_unsafe_char(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn tokens(tokens: Tokens) -> String {
    match tokens {
        Tokens::Count(n) => n.to_string(),
        Tokens::Unknown(_) => "unknown".into(),
    }
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

/// One `LABEL: value` line per field, without colour.
pub fn text(a: &Attempt) -> String {
    let s = &a.start;
    let mut out = String::new();
    let mut row = |label: &str, value: &str| {
        let _ = writeln!(out, "{label:<18}{}", escape(value));
    };
    row("ATTEMPT", &s.id);
    row("TASK", &s.task);
    row("REPOSITORY", &s.repo);
    if let Some(project) = &s.project {
        row("PROJECT", project);
    }
    row("TYPE", &s.kind);
    row("LEVEL", &s.level.to_string());
    row("MODEL", &s.model);
    row("AGENT", &s.agent);
    row("LANGUAGE", &s.language);
    row("LANE", &s.lane);
    row("PICKED BY", &s.picked_by);
    if let Some(from) = &s.escalated_from {
        row("ESCALATED FROM", from);
    }
    if let Some(approval) = &s.approval {
        row("APPROVAL", approval);
    }
    row("STARTED", &s.at);
    match &a.finish {
        None => row("OUTCOME", "(not finished)"),
        Some(f) => {
            row("FINISHED", &f.at);
            if let Some(secs) = a.duration_seconds {
                row("DURATION", &format!("{secs} s"));
            }
            row("OUTCOME", &f.outcome);
            row("TESTS FIRST PASS", yes_no(f.tests_first_pass));
            row("TRIES", &f.attempts.to_string());
            row("ESCALATED", yes_no(f.escalated));
            row("TOKENS IN", &tokens(f.tokens_in));
            row("TOKENS OUT", &tokens(f.tokens_out));
        }
    }
    if a.reviews.is_empty() {
        row("REVIEW", "(none)");
    }
    for r in &a.reviews {
        row(
            "REVIEW",
            &format!("{} by {} at {}", r.verdict, r.reviewer, r.at),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_characters_are_shown_not_sent() {
        let hostile = "a\u{1b}[2J\u{9b}b\u{202e}c\u{e0041}é";
        let shown = escape(hostile);
        assert!(!shown.chars().any(is_unsafe_char), "{shown}");
        assert!(shown.ends_with('é'));
        let json = json(&hostile).unwrap();
        assert!(!json.chars().any(is_unsafe_char), "{json}");
        assert_eq!(serde_json::from_str::<String>(&json).unwrap(), hostile);
    }

    #[test]
    fn contradicting_lines_are_reported_and_left_out() {
        let lines = [
            r#"{"v":1,"event":"finish","id":"a","at":"2026-12-22T10:01:05Z","outcome":"done","tests_first_pass":true,"attempts":1,"escalated":false,"tokens_in":1,"tokens_out":2}"#,
            r#"{"v":1,"event":"start","id":"a","at":"2026-12-22T10:00:00Z","task":"T1","repo":"acme/demo","type":"code","level":2,"model":"acme/m@1","agent":"dev-back","language":"rust","lane":"agent","picked_by":"matrix"}"#,
            r#"{"v":1,"event":"review","id":"zz","at":"2026-12-22T10:02:00Z","verdict":"accepted","reviewer":"operator"}"#,
        ];
        let mut content = Content::default();
        for (i, line) in [lines[0], lines[1], lines[0], lines[1], lines[2]]
            .iter()
            .enumerate()
        {
            let event = Event::from_line(line.as_bytes()).unwrap();
            content.events.push((i + 1, event));
        }
        let all = attempts(&mut content);
        assert_eq!(all.len(), 1);
        assert_eq!(all["a"].duration_seconds, Some(65));
        let numbers: Vec<usize> = content.skipped.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, [3, 4, 5]);
    }
}
