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
/// Deepest accepted nesting of a file, what the aliases bring included: a node is walked and freed
/// by recursion.
const MAX_DEPTH: usize = 40;
/// Values kept in all: each one takes far more memory than the two bytes that can write it.
const MAX_NODES: usize = 500_000;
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
    Map(Vec<(Rc<Node>, Rc<Node>)>),
}

impl Node {
    fn get(&self, key: &str) -> Option<&Rc<Node>> {
        let Self::Map(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(k, _)| k.text() == Some(key))
            .map(|(_, v)| v)
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// A list or a map being read.
struct Open {
    anchor: usize,
    map: bool,
    /// Those of a map alternate: a key, then its value.
    items: Vec<Rc<Node>>,
    /// The levels below, aliases included.
    height: usize,
}

impl Open {
    fn close(self) -> Node {
        if !self.map {
            return Node::List(self.items);
        }
        let mut items = self.items.into_iter();
        let pairs = std::iter::from_fn(|| Some((items.next()?, items.next()?)));
        Node::Map(pairs.collect())
    }
}

/// The first document of a file. An alias shares what it points to, as a key too, so that a few
/// lines cannot become gigabytes. `None`: not YAML, too deep, or more than the `left` values.
fn parse(text: &str, left: &mut usize) -> Option<Rc<Node>> {
    // Each with its height.
    let mut anchors: HashMap<usize, (Rc<Node>, usize)> = HashMap::new();
    let mut open: Vec<Open> = Vec::new();
    for event in Parser::new_from_str(text) {
        let (anchor, node, height) = match event.ok()?.0 {
            event @ (Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _)) => {
                open.push(Open {
                    anchor,
                    map: matches!(event, Event::MappingStart(..)),
                    items: Vec::new(),
                    height: 0,
                });
                (open.len() <= MAX_DEPTH).then_some(())?;
                continue;
            }
            Event::Scalar(value, _, anchor, _) => {
                (anchor, Rc::new(Node::Text(value.into_owned())), 0)
            }
            Event::Alias(anchor) => {
                let (node, height) = anchors.get(&anchor)?;
                // Zero stands for no anchor, as in the parser.
                (0, node.clone(), *height)
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let closed = open.pop()?;
                let (anchor, height) = (closed.anchor, closed.height);
                (anchor, Rc::new(closed.close()), height)
            }
            Event::DocumentEnd | Event::StreamEnd => return None,
            Event::Nothing | Event::StreamStart | Event::DocumentStart(_) => continue,
        };
        *left = left.checked_sub(1)?;
        if anchor != 0 {
            anchors.insert(anchor, (node.clone(), height));
        }
        let Some(parent) = open.last_mut() else {
            return Some(node);
        };
        parent.height = parent.height.max(height + 1);
        (parent.height <= MAX_DEPTH).then_some(())?;
        parent.items.push(node);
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
            .filter_map(|(e, with)| Some((e.text()?, Some(&**with))))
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
        // One of each: GitHub refuses a key given twice.
        .take(2)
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
            .or(id.text())
            .unwrap_or_default();
        let matrix = job.get("strategy").and_then(|s| s.get("matrix")).is_some();
        let variable = (matrix || own.contains("${{")).then_some(Reason::Variable);
        // An alias can give the same long name to every job: only what tells that it is too long
        // is copied.
        let own: String = own.chars().take(MAX_NAME_CHARS + 1).collect();
        let (name, reason) = match prefix {
            None => (own, variable),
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
    let mut left = MAX_NODES;
    for file in files {
        match parse(&file.text, &mut left)
            .filter(|w| w.get("on").is_some() && w.get("jobs").is_some())
        {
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

        // The same, as a key: its text is not copied.
        let long = "k".repeat(1000);
        let keys = format!(
            "on: pull_request\nx: &x {long}\ny:\n{}jobs:\n  *x : {{}}\n  a: {{name: *x }}\n",
            "  - *x : 1\n".repeat(2000)
        );
        let mut left = MAX_NODES;
        let Some(Node::Map(entries)) = parse(&keys, &mut left).map(|n| Rc::try_unwrap(n).unwrap())
        else {
            panic!("not read");
        };
        // The anchor and every use of it are one value.
        assert_eq!(Rc::strong_count(&entries[1].1), 2003);
        let all = listed(&[("keys.yml", &keys)]);
        assert_eq!(all, [("k".repeat(200), Some(Reason::Twice))]);

        // Each alias adds a level, though the file is flat.
        let chain = |links: usize| {
            let mut text = String::from("on: pull_request\nx0: &x0 [a]\n");
            for i in 1..links {
                text += &format!("x{i}: &x{i} [*x{}]\n", i - 1);
            }
            text + "jobs: {a: {}}\n"
        };
        assert!(found(&[("chain.yml", &chain(MAX_DEPTH - 1))])
            .unread
            .is_empty());
        for links in [MAX_DEPTH, 25_000] {
            let all = found(&[("chain.yml", &chain(links))]);
            assert_eq!((all.jobs.len(), all.unread.len()), (0, 1), "{links}");
        }

        // What the files hold together is bounded too.
        let wide = format!(
            "on: pull_request\njobs: {{a: {{}}}}\nx: [{}]\n",
            "a,".repeat(120_000)
        );
        let all = found(&[("w.yml", wide.as_str()); 6]);
        assert_eq!(all.unread.len(), 2);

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
