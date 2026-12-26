//! The jobs of GitHub Actions, by the name of the check each one reports: this is what a ruleset
//! can require, never a step. The files come from the repository and are untrusted: their size,
//! their depth and the number of jobs are bounded, and nothing in them is run or evaluated.

use std::collections::HashMap;
use std::rc::Rc;

use saphyr_parser::{Event, Parser};
use serde::Serialize;
use spillway_routing::plain;

/// The folder GitHub reads, without the ones below it.
pub const FOLDER: &str = ".github/workflows";
/// Deepest accepted nesting of a file.
const MAX_DEPTH: usize = 40;
/// Jobs read in all, those of the called workflows included.
const MAX_JOBS: usize = 500;
/// Workflows that call one another; GitHub accepts ten.
const MAX_CALLS: usize = 10;
/// Longest name the definition accepts.
const MAX_NAME_CHARS: usize = 200;

/// Why a check cannot be required.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// Its name holds a value known only when it runs, as with a matrix.
    Variable,
    NotOnPullRequests,
    /// A filter leaves some pull requests, or some updates of them, without the check: GitHub
    /// would wait for it for ever.
    SomePullRequests,
    /// Two jobs report the same name: one would answer for the other.
    Twice,
    /// It calls a workflow that is not read here: the names of its jobs are not known.
    Elsewhere,
    /// The definition of the project does not accept such a name.
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Job {
    /// Exactly as GitHub shows it, unless `reason` is `name`.
    pub name: String,
    pub files: Vec<String>,
    /// `null`: it can be required.
    pub reason: Option<Reason>,
}

/// A file of the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Those that can be required first.
    pub jobs: Vec<Job>,
    /// The files that say nothing usable.
    pub unread: Vec<String>,
}

/// A value, without its type: `on`, `true` and `1` are the text that was written.
#[derive(Debug)]
enum Node {
    Text(String),
    List(Vec<Rc<Node>>),
    Map(Vec<(String, Rc<Node>)>),
}

impl Node {
    fn get(&self, key: &str) -> Option<&Rc<Node>> {
        let Self::Map(entries) = self else {
            return None;
        };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// A list or a map being read, with its anchor.
enum Open {
    List(usize, Vec<Rc<Node>>),
    /// The key read last still waits for its value.
    Map(usize, Vec<(String, Rc<Node>)>, Option<String>),
}

/// The first document of a file. An alias shares what it points to, so that a few lines cannot
/// become gigabytes. `None`: not YAML, or too deep.
fn parse(text: &str) -> Option<Rc<Node>> {
    let mut anchors: HashMap<usize, Rc<Node>> = HashMap::new();
    let mut open: Vec<Open> = Vec::new();
    for event in Parser::new_from_str(text) {
        let (anchor, node) = match event.ok()?.0 {
            Event::SequenceStart(anchor, _) => {
                open.push(Open::List(anchor, Vec::new()));
                (open.len() <= MAX_DEPTH).then_some(())?;
                continue;
            }
            Event::MappingStart(anchor, _) => {
                open.push(Open::Map(anchor, Vec::new(), None));
                (open.len() <= MAX_DEPTH).then_some(())?;
                continue;
            }
            Event::Scalar(value, _, anchor, _) => (anchor, Rc::new(Node::Text(value.into_owned()))),
            // Zero stands for no anchor, below as in the parser.
            Event::Alias(anchor) => (0, anchors.get(&anchor)?.clone()),
            Event::SequenceEnd | Event::MappingEnd => match open.pop()? {
                Open::List(anchor, items) => (anchor, Rc::new(Node::List(items))),
                Open::Map(anchor, entries, _) => (anchor, Rc::new(Node::Map(entries))),
            },
            Event::DocumentEnd | Event::StreamEnd => return None,
            Event::Nothing | Event::StreamStart | Event::DocumentStart(_) => continue,
        };
        if anchor != 0 {
            anchors.insert(anchor, node.clone());
        }
        match open.last_mut() {
            None => return Some(node),
            Some(Open::List(_, items)) => items.push(node),
            Some(Open::Map(_, entries, key)) => match key.take() {
                Some(key) => entries.push((key, node)),
                None => *key = Some(node.text().unwrap_or_default().to_string()),
            },
        }
    }
    None
}

/// When a workflow runs, as far as a pull request is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Runs {
    /// `None`: it can be required.
    reason: Option<Reason>,
    /// It may report on the last commit of a pull request, a push included.
    reports: bool,
    /// Only another workflow starts it.
    called_only: bool,
}

fn runs(on: &Node) -> Runs {
    let events: Vec<(&str, Option<&Node>)> = match on {
        Node::Text(event) => vec![(event, None)],
        Node::List(events) => events
            .iter()
            .filter_map(|e| Some((e.text()?, None)))
            .collect(),
        Node::Map(events) => events
            .iter()
            .map(|(e, with)| (&**e, Some(&**with)))
            .collect(),
    };
    let whole = |with: &Option<&Node>| {
        let Some(with) = with else { return true };
        let types = match with.get("types").map(|types| &**types) {
            None => return with.get("paths").is_none() && with.get("paths-ignore").is_none(),
            Some(Node::Text(one)) => vec![one.as_str()],
            Some(Node::List(all)) => all.iter().filter_map(|t| t.text()).collect(),
            Some(Node::Map(_)) => Vec::new(),
        };
        ["opened", "synchronize"].iter().all(|t| types.contains(t))
            && with.get("paths").is_none()
            && with.get("paths-ignore").is_none()
    };
    let requests: Vec<_> = events
        .iter()
        .filter(|(event, _)| matches!(*event, "pull_request" | "pull_request_target"))
        .collect();
    Runs {
        reason: if requests.is_empty() {
            Some(Reason::NotOnPullRequests)
        } else if requests.iter().any(|(_, with)| whole(with)) {
            None
        } else {
            Some(Reason::SomePullRequests)
        },
        reports: !requests.is_empty() || events.iter().any(|(event, _)| *event == "push"),
        called_only: !events.is_empty() && events.iter().all(|(e, _)| *e == "workflow_call"),
    }
}

/// The checks of the jobs of a workflow, and why their name alone cannot be relied on. `prefix`:
/// the job that calls it. Stops at `left` jobs.
fn checks(
    files: &HashMap<&str, Rc<Node>>,
    workflow: &Node,
    prefix: Option<(&str, Option<Reason>)>,
    calls: usize,
    left: &mut usize,
    all: &mut Vec<(String, Option<Reason>)>,
) {
    let Some(Node::Map(jobs)) = workflow.get("jobs").map(|jobs| &**jobs) else {
        return;
    };
    for (id, job) in jobs {
        if *left == 0 {
            return;
        }
        *left -= 1;
        let own = job
            .get("name")
            .and_then(|name| name.text())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(id);
        let matrix = job.get("strategy").and_then(|s| s.get("matrix")).is_some();
        let variable = (matrix || own.contains("${{")).then_some(Reason::Variable);
        let (name, reason) = match prefix {
            None => (own.to_string(), variable),
            Some((caller, reason)) => (format!("{caller} / {own}"), reason.or(variable)),
        };
        let Some(called) = job.get("uses") else {
            all.push((name, reason));
            continue;
        };
        let local = called
            .text()
            .and_then(|path| {
                path.strip_prefix("./")?
                    .strip_prefix(FOLDER)?
                    .strip_prefix('/')
            })
            .and_then(|file| files.get(file))
            .filter(|_| calls < MAX_CALLS);
        match local {
            Some(called) => checks(files, called, Some((&name, reason)), calls + 1, left, all),
            None => all.push((format!("{name} / …"), Some(Reason::Elsewhere))),
        }
    }
}

/// Every check the files can report, each name once.
pub fn jobs(files: &[File]) -> Found {
    let mut unread = Vec::new();
    let mut read = Vec::new();
    for file in files {
        match parse(&file.text).filter(|w| w.get("on").is_some() && w.get("jobs").is_some()) {
            Some(workflow) => read.push((file.name.as_str(), workflow)),
            None => unread.push(plain(&file.name)),
        }
    }
    let by_name: HashMap<&str, Rc<Node>> = read.iter().cloned().collect();

    struct Seen {
        name: String,
        file: String,
        reason: Option<Reason>,
        reports: bool,
    }
    let mut left = MAX_JOBS;
    let mut seen: Vec<Seen> = Vec::new();
    for (file, workflow) in &read {
        let Some(runs) = workflow.get("on").map(|on| runs(on)) else {
            continue;
        };
        // Its jobs are listed under the ones that call it.
        if runs.called_only {
            continue;
        }
        let mut found = Vec::new();
        checks(&by_name, workflow, None, 0, &mut left, &mut found);
        if left == 0 {
            unread.push(plain(file));
        }
        seen.extend(found.into_iter().map(|(name, reason)| {
            let shown: String = plain(&name).chars().take(MAX_NAME_CHARS).collect();
            let usable = shown == name;
            Seen {
                name: shown,
                file: plain(file),
                reason: match runs.reason {
                    Some(Reason::NotOnPullRequests) => runs.reason,
                    _ if !usable => Some(Reason::Name),
                    when => reason.or(when),
                },
                reports: runs.reports,
            }
        }));
    }

    let mut jobs: Vec<Job> = Vec::new();
    for one in &seen {
        if jobs.iter().any(|job| job.name == one.name) {
            continue;
        }
        let same: Vec<&Seen> = seen.iter().filter(|other| other.name == one.name).collect();
        let reporting: Vec<&Seen> = same.iter().copied().filter(|s| s.reports).collect();
        let (from, reason) = match reporting[..] {
            [] => (same, one.reason),
            [only] => (reporting, only.reason),
            [first, ..] => {
                let known = matches!(first.reason, Some(Reason::Variable | Reason::Elsewhere));
                let reason = first.reason.filter(|_| known).unwrap_or(Reason::Twice);
                (reporting, Some(reason))
            }
        };
        let mut files: Vec<String> = from.iter().map(|s| s.file.clone()).collect();
        files.dedup();
        jobs.push(Job {
            name: one.name.clone(),
            files,
            reason,
        });
    }
    jobs.sort_by_key(|job| job.reason.is_some());
    Found { jobs, unread }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(files: &[(&str, &str)]) -> Found {
        let files: Vec<File> = files
            .iter()
            .map(|(name, text)| File {
                name: name.to_string(),
                text: text.to_string(),
            })
            .collect();
        jobs(&files)
    }

    /// `name`, and why it cannot be required.
    fn listed(files: &[(&str, &str)]) -> Vec<(String, Option<Reason>)> {
        let jobs = found(files).jobs.into_iter();
        jobs.map(|job| (job.name, job.reason)).collect()
    }

    fn one(on: &str) -> Option<Reason> {
        let text = format!("on: {on}\njobs:\n  a:\n    runs-on: x\n");
        listed(&[("ci.yml", &text)])[0].1
    }

    #[test]
    fn a_check_has_the_name_of_its_job_or_else_its_identifier() {
        let text = "on: [push, pull_request]\njobs:\n  build:\n    steps:\n      - name: Step\n  \
                    review:\n    name: Code review\n  empty:\n    name: ''\n";
        assert_eq!(
            listed(&[("ci.yml", text)]),
            [("build", None), ("Code review", None), ("empty", None)]
                .map(|(name, why)| (name.to_string(), why))
        );
    }

    #[test]
    fn only_what_runs_on_every_pull_request_can_be_required() {
        for on in [
            "pull_request",
            "[push, pull_request]",
            "pull_request_target",
            "{pull_request: }",
            "{pull_request: {branches: [main]}}",
            "{pull_request: {types: [opened, synchronize, reopened]}}",
            "{pull_request: {paths: [docs/**]}, pull_request_target: }",
        ] {
            assert_eq!(one(on), None, "{on}");
        }
        for on in [
            "push",
            "[push]",
            "{schedule: [{cron: '0 3 * * *'}]}",
            "workflow_dispatch",
        ] {
            assert_eq!(one(on), Some(Reason::NotOnPullRequests), "{on}");
        }
        for on in [
            "{pull_request: {paths: [docs/**]}}",
            "{pull_request: {paths-ignore: [docs/**]}}",
            "{pull_request: {types: [labeled]}}",
            "{pull_request: {types: opened}}",
        ] {
            assert_eq!(one(on), Some(Reason::SomePullRequests), "{on}");
        }
    }

    #[test]
    fn a_name_known_only_when_it_runs_cannot_be_required() {
        let text = "on: pull_request\njobs:\n  test:\n    strategy:\n      matrix:\n        \
                    node: [20, 22]\n  named:\n    name: test ${{ inputs.os }}\n";
        assert_eq!(
            listed(&[("ci.yml", text)]),
            [
                ("test".to_string(), Some(Reason::Variable)),
                ("test ${{ inputs.os }}".to_string(), Some(Reason::Variable))
            ]
        );
    }

    #[test]
    fn a_name_two_jobs_report_cannot_be_required() {
        let ci = "on: pull_request\njobs:\n  lint: {}\n  build: {}\n";
        let docs = "on: push\njobs:\n  lint: {}\n";
        let nightly = "on: {schedule: []}\njobs:\n  build: {}\n  audit: {}\n";
        let all = found(&[("ci.yml", ci), ("docs.yml", docs), ("nightly.yml", nightly)]);
        let job = |name: &str, files: &[&str], reason| Job {
            name: name.into(),
            files: files.iter().map(|f| f.to_string()).collect(),
            reason,
        };
        assert_eq!(
            all.jobs,
            [
                // A scheduled run reports on another commit.
                job("build", &["ci.yml"], None),
                job("lint", &["ci.yml", "docs.yml"], Some(Reason::Twice)),
                job("audit", &["nightly.yml"], Some(Reason::NotOnPullRequests)),
            ]
        );
        let twice = "on: pull_request\njobs:\n  a: {name: x}\n  b: {name: x}\n";
        let both = found(&[("ci.yml", twice)]).jobs;
        assert_eq!(both, [job("x", &["ci.yml"], Some(Reason::Twice))]);
    }

    #[test]
    fn a_called_workflow_gives_its_jobs_the_name_of_the_caller() {
        let ci = "on: pull_request\njobs:\n  review:\n    name: Reviews\n    \
                  uses: ./.github/workflows/review.yml\n  other:\n    \
                  uses: acme/ci/.github/workflows/x.yml@v1\n  gone:\n    \
                  uses: ./.github/workflows/gone.yml\n";
        let review = "on:\n  workflow_call:\njobs:\n  code: {}\n  security: {name: Security}\n";
        assert_eq!(
            listed(&[("ci.yml", ci), ("review.yml", review)]),
            [
                ("Reviews / code", None),
                ("Reviews / Security", None),
                ("other / …", Some(Reason::Elsewhere)),
                ("gone / …", Some(Reason::Elsewhere)),
            ]
            .map(|(name, why)| (name.to_string(), why))
        );
    }

    #[test]
    fn a_hostile_file_costs_nothing() {
        // Workflows that call one another, twice at each level.
        let calls = "on: [pull_request, workflow_call]\njobs:\n  \
                     a: {uses: ./.github/workflows/a.yml}\n  b: {uses: ./.github/workflows/a.yml}\n";
        let all = found(&[("a.yml", calls)]);
        assert!(all.jobs.len() <= MAX_JOBS);
        assert_eq!(all.unread, ["a.yml"]);

        // Aliases of aliases.
        let mut bomb = String::from("on: pull_request\nx0: &x0 [a, a]\n");
        for i in 1..30 {
            let last = i - 1;
            bomb += &format!("x{i}: &x{i} [*x{last}, *x{last}]\n");
        }
        bomb += "jobs:\n  a: {steps: *x29}\n";
        assert_eq!(listed(&[("bomb.yml", &bomb)]), [("a".to_string(), None)]);

        let deep = format!("on: pull_request\njobs: {}", "[".repeat(100_000));
        for text in [&deep, "on: [", "", "a string", "on: push", "*x"] {
            let all = found(&[("bad\u{1b}.yml", text)]);
            assert!(all.jobs.is_empty(), "{:?}", all.jobs);
            assert_eq!(all.unread, ["bad\\u{1b}.yml"]);
        }
    }

    #[test]
    fn a_name_the_definition_would_refuse_is_shown_and_never_offered() {
        let long = "x".repeat(300);
        let text =
            format!("on: pull_request\njobs:\n  a: {{name: \"b\\e[2J\"}}\n  c: {{name: {long}}}\n");
        let all = listed(&[("ci.yml", &text)]);
        assert_eq!(all[0], ("b\\u{1b}[2J".to_string(), Some(Reason::Name)));
        assert_eq!(all[1], ("x".repeat(200), Some(Reason::Name)));
    }
}
