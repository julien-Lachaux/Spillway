//! Publish the reviewed work of a task from this workstation, which alone pushes, and report what
//! became of its pull request.
//!
//! The branch comes from a machine where agents work: nothing of it is checked out or run here.
//! The reviewed commit is fetched, compared, and pushed by its id. With a clone of the operator,
//! the `pre-push` hook of that clone runs. Without one, the commit goes through a temporary
//! repository where no hook runs, and `spillway-project check` reads it before it is sent.
//!
//! Every step can be run again: a branch already sent and a pull request already open are found.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway_common::repository::{Repository, RepositoryList};
use spillway_common::request::Actor;
use spillway_common::workspace::Workspace;
use spillway_routing::plain;

use crate::client::{self, Environment};
use crate::deploy::{private_folder, state_folder, token};
use crate::failure::{coded, failed, of, usage, Failure};
use crate::{environments, github, own_key, programs, transport};

pub const MAX_TITLE_CHARS: usize = 200;
/// What is kept of the output of a check or of `git`.
const MAX_LINES: usize = 40;
const MAX_LINE_CHARS: usize = 300;
/// The exit status of `spillway-project` when the files of the project are to be corrected.
const PROJECT_AT_FAULT: i32 = 1;

/// What a publication is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The branch, from the environment of the task.
    Fetch,
    /// It is the commit the reviewers accepted.
    Verify,
    /// The check before sending, then the push.
    Push,
    PullRequest,
}

/// What the operator chooses.
#[derive(Default)]
pub struct Choice<'a> {
    /// Without one, the title of the task.
    pub title: Option<&'a str>,
    /// A clone of the operator, whose hook runs.
    pub clone: Option<&'a Path>,
    /// The reviewed commit the operator was shown: nothing else is sent.
    pub commit: Option<&'a str>,
    /// Hears what does not stop the publication.
    pub told: Option<&'a dyn Fn(&str)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Published {
    Opened { repository: String, number: u64 },
    Already { number: u64 },
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn call(on: &Environment, command: &str, args: Value, actor: &Actor) -> Result<Value, Failure> {
    on.orchestrator(command, object(args), actor)
        .map_err(|p| of(&on.name, &p))
}

fn show(on: &Environment, id: &str, actor: &Actor) -> Result<Value, Failure> {
    Ok(call(on, "task.show", json!({ "task": id }), actor)?["task"].take())
}

fn text<'a>(task: &'a Value, name: &str) -> Result<&'a str, Failure> {
    task[name]
        .as_str()
        .ok_or_else(|| failed(format!("the task has no {name}")))
}

fn plain_word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(['-', '.'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `owner/name` of a `github/owner/name` remote.
pub fn on_github(remote: &str) -> Option<&str> {
    remote.strip_prefix("github/").filter(|s| {
        s.split_once('/')
            .is_some_and(|(o, n)| plain_word(o) && plain_word(n))
    })
}

fn slug(repository: &Repository) -> Result<&str, Failure> {
    on_github(&repository.remote).ok_or_else(|| {
        coded(
            "not_on_github",
            "only a repository on GitHub can be published",
        )
    })
}

/// The environment of the task, and its repository there.
fn place(task: &Value, actor: &Actor) -> Result<(Environment, Repository), Failure> {
    let name = text(task, "environment")?;
    let on = environments::folder()
        .and_then(|folder| Environment::listed(&folder, name))
        .map_err(failed)?
        .ok_or_else(|| {
            coded(
                "unknown_environment",
                format!(
                    "unknown environment '{}': see 'spillway env ls'",
                    plain(name)
                ),
            )
        })?;
    let project = text(task, "project")?;
    let list = on
        .read("repo.list", Map::new(), actor)
        .and_then(client::typed::<RepositoryList>)
        .map_err(|p| of(&on.name, &p))?;
    let repository = list
        .called(project)
        .map_err(failed)?
        .ok_or_else(|| failed("the environment no longer holds the repository of the task"))?;
    Ok((on, repository))
}

/// What a program said, cleaned and bounded, one line each.
fn said(output: &std::process::Output) -> String {
    lines(&[&output.stderr, &output.stdout])
}

fn lines(streams: &[&[u8]]) -> String {
    let text: Vec<_> = streams.iter().map(|b| String::from_utf8_lossy(b)).collect();
    let lines: Vec<String> = text
        .iter()
        .flat_map(|t| t.lines())
        .filter(|l| !l.trim().is_empty())
        .map(|l| plain(&l.chars().take(MAX_LINE_CHARS).collect::<String>()))
        .collect();
    lines[lines.len().saturating_sub(MAX_LINES)..].join("\n")
}

/// Where Git works: a clone of the operator, or a temporary repository.
struct Work {
    folder: PathBuf,
    /// Hooks run and `origin` is where to push: only in a clone of the operator.
    own_clone: bool,
}

impl Work {
    /// The clone must push where the repository of the task is.
    fn clone_of(clone: &Path, slug: &str) -> Result<Self, Failure> {
        let work = Self {
            folder: clone.into(),
            own_clone: true,
        };
        let url = work.git(None, &["remote", "get-url", "--push", "origin"])?;
        let url = url.trim_end_matches('/').trim_end_matches(".git");
        let expected = [
            format!("git@github.com:{slug}"),
            format!("ssh://git@github.com/{slug}"),
            format!("https://github.com/{slug}"),
        ];
        if expected.iter().any(|e| e.eq_ignore_ascii_case(url)) {
            Ok(work)
        } else {
            Err(failed(format!(
                "the origin of this clone is not github.com/{slug}"
            )))
        }
    }

    /// An empty repository, closed to the other accounts. One an interrupted run left is replaced.
    fn temporary(branch: &str) -> Result<Self, Failure> {
        let cannot = |e: std::io::Error| failed(format!("cannot prepare the publication: {e}"));
        let parent = state_folder()?.join("publish");
        private_folder(&parent).map_err(cannot)?;
        let folder = parent.join(branch.replace('/', "--"));
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(cannot)?;
        }
        private_folder(&folder).map_err(cannot)?;
        let work = Self {
            folder,
            own_clone: false,
        };
        // No template: it could bring hooks.
        work.git(None, &["init", "--quiet", "--template="])?;
        Ok(work)
    }

    fn git(&self, ssh: Option<&str>, args: &[&str]) -> Result<String, Failure> {
        let output = self.command(ssh, args).output();
        Self::answer(args[0], output)
    }

    /// With the operator's own access to GitHub: the key of this account may need its passphrase,
    /// which the application was given or asks for.
    fn push(&self, args: &[&str]) -> Result<(), Failure> {
        let mut command = self.command(None, args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let (output, locked) = own_key::with_git(command, |mut command, started| {
            let child = command.spawn()?;
            started(child.id());
            child.wait_with_output()
        });
        Self::answer(args[0], output)
            .map(|_| ())
            .map_err(|failure| match locked {
                Some(key) => own_key::is_locked(&key),
                None => push_failure(failure),
            })
    }

    fn command(&self, ssh: Option<&str>, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        programs::quiet(&mut command);
        if !self.own_clone {
            command
                .args(["-c", "core.hooksPath=/dev/null"])
                .stdin(Stdio::null())
                .env("GIT_TERMINAL_PROMPT", "0");
        }
        command
            .arg("-C")
            .arg(&self.folder)
            .args(args)
            // Refusals are recognised by their English text.
            .env("LC_ALL", "C");
        if let Some(ssh) = ssh {
            command.env("GIT_SSH_COMMAND", ssh);
        }
        command
    }

    fn answer(
        what: &str,
        output: std::io::Result<std::process::Output>,
    ) -> Result<String, Failure> {
        let output = output.map_err(|e| failed(format!("cannot run git: {e}")))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            Err(failed(format!("git {what}: {}", said(&output))))
        }
    }

    /// What the managed `pre-push` hook has a runner do: `spillway-project` reads the commit, and
    /// runs nothing of it. A project without a lock has nothing to check. The version the project
    /// pins may not be on this workstation yet: it is fetched first, as the check never downloads.
    fn check(&self, commit: &str, told: Option<&dyn Fn(&str)>) -> Result<(), Failure> {
        let lock = format!("{commit}:.spillway/lock.toml");
        if self.git(None, &["cat-file", "-e", &lock]).is_err() {
            return Ok(());
        }
        let program =
            programs::find_same_version(programs::PROJECT).map_err(|t| t.of(programs::PROJECT))?;
        for step in ["fetch", "check"] {
            let mut command = Command::new(&program);
            programs::quiet(&mut command);
            let output = command
                .args([step, "--rev", commit, "--project-dir"])
                .arg(&self.folder)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| failed(format!("cannot run spillway-project: {e}")))?;
            match output.status.code() {
                // On stderr: a version whose signature could not be checked.
                Some(0) => {
                    let warning = lines(&[&output.stderr]);
                    if let Some(told) = told.filter(|_| !warning.is_empty()) {
                        told(&warning);
                    }
                }
                Some(PROJECT_AT_FAULT) => {
                    return Err(coded("publication_check_failed", said(&output)))
                }
                // This workstation: the version is missing, too old, or cannot be downloaded.
                _ => return Err(coded("publication_check_unavailable", said(&output))),
            }
        }
        Ok(())
    }
}

impl Drop for Work {
    /// The code of a private repository does not stay on the workstation.
    fn drop(&mut self) {
        if !self.own_clone {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

/// Why GitHub did not take the branch.
fn push_failure(failure: Failure) -> Failure {
    let said = |words: &[&str]| words.iter().any(|w| failure.message.contains(w));
    let code = if said(&["Permission denied ("]) {
        "git_key_refused"
    } else if said(&["HOST IDENTIFICATION HAS CHANGED"]) {
        "git_host_changed"
    } else if said(&["Host key verification failed"]) {
        "git_host_unknown"
    } else if said(&[
        "Could not resolve host",
        "Connection timed out",
        "Connection refused",
        "Network is unreachable",
        "No route to host",
    ]) {
        "github_unreachable"
    } else {
        "publication_push_refused"
    };
    coded(code, failure.message)
}

/// `github` answers with a text: the network, or GitHub.
pub fn github_failure(refused: &str, why: String) -> Failure {
    let code = if why.starts_with(github::UNREACHABLE) {
        "github_unreachable"
    } else if why.starts_with("GitHub answered 403") {
        "github_forbidden"
    } else {
        refused
    };
    coded(code, why)
}

fn linked() -> Result<github::Token, Failure> {
    token().map_err(|f| {
        if [github::KEYCHAIN_MISSING, github::KEYCHAIN_UNAVAILABLE].contains(&f.code.as_str()) {
            return f;
        }
        github_failure("github_not_linked", f.message)
    })
}

/// The title of the pull request: what the operator wrote, or the title of the task.
fn title(chosen: Option<&str>, task: &Value) -> Result<String, Failure> {
    let title = plain(chosen.map_or_else(|| text(task, "title"), Ok)?.trim());
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(usage(format!(
            "the title of a pull request has 1 to {MAX_TITLE_CHARS} characters"
        )));
    }
    Ok(title)
}

/// A commit on its way from the environment that holds its branch to GitHub.
struct Sent<'a> {
    on: &'a Environment,
    repository: &'a Repository,
    /// `owner/name`.
    slug: &'a str,
    branch: &'a str,
    commit: &'a str,
}

impl Sent<'_> {
    /// Fetch the branch, compare it, check the commit and push it by its id. The token to open its
    /// pull request with.
    fn send(
        &self,
        work: &Work,
        told: Option<&dyn Fn(&str)>,
        report: &mut dyn FnMut(Step),
    ) -> Result<github::Token, Failure> {
        let dir = &self.repository.dir;
        let safe_dir = dir.starts_with('/')
            && dir
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        if !safe_dir {
            return Err(failed("the environment names an unexpected folder"));
        }
        let (url, ssh) = match &self.on.remote {
            None => (dir.clone(), None),
            Some(named) => {
                let folder = environments::folder().map_err(failed)?;
                let pin = transport::Pin {
                    name: named.name.clone(),
                    file: environments::key_file(&folder, &named.name),
                    learn: false,
                };
                let ssh = transport::git_ssh(&pin).map_err(failed)?;
                (format!("{}:{dir}", named.address), Some(ssh))
            }
        };
        let reference = format!("refs/heads/{}", self.branch);
        let fetch = [
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            &url,
            &reference,
        ];
        work.git(ssh.as_deref(), &fetch)
            .map_err(|f| coded("publication_fetch_failed", f.message))?;

        report(Step::Verify);
        if work.git(None, &["rev-parse", "FETCH_HEAD"])? != self.commit {
            return Err(coded(
                "publication_moved",
                "the branch moved since it was reviewed or shown: nothing was pushed",
            ));
        }

        report(Step::Push);
        if !work.own_clone {
            work.check(self.commit, told)?;
        }
        // Before anything is sent: without it, no pull request could be opened.
        let token = linked()?;
        let forge = format!("git@github.com:{}.git", self.slug);
        let target = if work.own_clone { "origin" } else { &forge };
        let spec = format!("{}:{reference}", self.commit);
        let push = ["push", "--quiet", "--no-recurse-submodules", target, &spec];
        work.push(&push)?;
        Ok(token)
    }
}

/// Send the reviewed commit of a task to GitHub and open its pull request. `report` hears of each
/// step before it starts.
pub fn publish(
    orchestrator: &Environment,
    id: &str,
    choice: &Choice<'_>,
    actor: &Actor,
    report: &mut dyn FnMut(Step),
) -> Result<Published, Failure> {
    report(Step::Fetch);
    let task = show(orchestrator, id, actor)?;
    if task["state"] != "review" || task["waiting_reason"] != "publication" {
        return Err(coded(
            "invalid_state",
            "the task does not wait for publication",
        ));
    }
    if let Some(number) = task["pull_request"]["number"].as_u64() {
        return Ok(Published::Already { number });
    }
    let title = title(choice.title, &task)?;
    let branch = text(&task, "branch")?;
    // Only a branch the orchestrator made: never one that matters.
    if !branch.strip_prefix("task/").is_some_and(plain_word) {
        return Err(failed("the branch of the task is not a task branch"));
    }
    let commit = text(&task, "accepted")?;
    if !(commit.len() >= 40 && commit.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(failed("the reviewed commit of the task is not a commit id"));
    }
    if choice.commit.is_some_and(|shown| shown != commit) {
        return Err(coded(
            "publication_outdated",
            "another commit was reviewed since the one shown: nothing was pushed",
        ));
    }
    let (on, repository) = place(&task, actor)?;
    let slug = slug(&repository)?;
    let work = match choice.clone {
        Some(clone) => Work::clone_of(clone, slug)?,
        None => Work::temporary(branch)?,
    };

    let sent = Sent {
        on: &on,
        repository: &repository,
        slug,
        branch,
        commit,
    };
    let token = sent.send(&work, choice.told, report)?;

    report(Step::PullRequest);
    let base = repository.default_branch.as_deref().unwrap_or("main");
    let body = format!("Task {}.", plain(id));
    let (number, title) = github::open_pull_request(&token, slug, branch, base, &title, &body)
        .map_err(|why| github_failure("pull_request_refused", why))?;
    let publication = json!({"task": id, "number": number, "title": title});
    call(orchestrator, "task.publication", publication, actor).map_err(|f| Failure {
        code: "publication_not_recorded".into(),
        subject: Some(number.to_string()),
        ..f
    })?;
    Ok(Published::Opened {
        repository: slug.into(),
        number,
    })
}

/// Whether Git takes this name for a branch, and nothing else can be read in it.
fn is_branch(name: &str) -> bool {
    let mut command = Command::new("git");
    programs::quiet(&mut command);
    let known = command
        .args(["check-ref-format", &format!("refs/heads/{name}")])
        .stdin(Stdio::null())
        .status();
    !name.starts_with('-') && known.is_ok_and(|s| s.success())
}

/// Send the branch of a workspace, filled by hand, and open its pull request, or find the one that
/// is open. `commit` is the one the operator was shown: nothing else is sent. Answers its number.
pub fn publish_workspace(
    on: &Environment,
    slug: &str,
    title: &str,
    commit: &str,
    actor: &Actor,
    report: &mut dyn FnMut(Step),
) -> Result<u64, Failure> {
    report(Step::Fetch);
    let title = self::title(Some(title), &Value::Null)?;
    let read = |command| on.read(command, Map::new(), actor);
    let workspaces = read("workspace.list")
        .and_then(|mut data| {
            let all = data.get_mut("workspaces").map(Value::take);
            client::typed::<Vec<Workspace>>(all.unwrap_or_default())
        })
        .map_err(|p| of(&on.name, &p))?;
    let workspace = workspaces
        .into_iter()
        .find(|w| w.slug == slug)
        .ok_or_else(|| coded("unknown_workspace", "the environment has no such workspace"))?;
    let repository = read("repo.list")
        .and_then(client::typed::<RepositoryList>)
        .map_err(|p| of(&on.name, &p))?
        .repositories
        .into_iter()
        .find(|r| r.project == workspace.project)
        .ok_or_else(|| failed("the environment does not say where this project comes from"))?;
    let github = self::slug(&repository)?;
    let base = repository.default_branch.as_deref().unwrap_or("main");
    let branch = workspace.branch.as_str();
    // Never a branch that pull requests protect, nor work that a task has reviewed.
    if [base, "main", "master"].contains(&branch) || branch.starts_with("task/") {
        return Err(coded(
            "invalid_state",
            "no pull request is opened from a main branch, and a task publishes its own",
        ));
    }
    if !is_branch(branch) || !plain_word(slug) {
        return Err(failed("the environment names an unexpected branch"));
    }
    let sent = Sent {
        on,
        repository: &repository,
        slug: github,
        branch,
        commit,
    };
    let token = sent.send(&Work::temporary(slug)?, None, report)?;

    report(Step::PullRequest);
    let (number, _) = github::open_pull_request(&token, github, branch, base, &title, "")
        .map_err(|why| github_failure("pull_request_refused", why))?;
    Ok(number)
}

/// The number of the task's pull request, and what GitHub says of it now.
fn pull_request(task: &Value, actor: &Actor) -> Result<(u64, &'static str), Failure> {
    let number = task["pull_request"]["number"]
        .as_u64()
        .ok_or_else(|| coded("invalid_state", "the task has no pull request"))?;
    let (_, repository) = place(task, actor)?;
    let slug = slug(&repository)?;
    let state = github::pull_request_state(&linked()?, slug, number)
        .map_err(|why| github_failure("failed", why))?;
    Ok((number, state))
}

/// Tell the orchestrator what became of the pull request: its number and state.
pub fn sync(
    orchestrator: &Environment,
    id: &str,
    actor: &Actor,
) -> Result<(u64, &'static str), Failure> {
    let task = show(orchestrator, id, actor)?;
    let (number, state) = pull_request(&task, actor)?;
    // Reopened on GitHub after it was closed: the orchestrator hears of it too.
    let known = task["pull_request"]["state"].as_str() == Some(state);
    if task["state"] == "review" && !known {
        let report = json!({"task": id, "state": state});
        call(orchestrator, "task.pull-request", report, actor)?;
    }
    Ok((number, state))
}

/// A pull request closed without merge says nothing of the work: only the operator does. The
/// number and the state of the pull request, or `None` for a task that was already done.
pub fn done(
    orchestrator: &Environment,
    id: &str,
    actor: &Actor,
) -> Result<Option<(u64, &'static str)>, Failure> {
    let task = show(orchestrator, id, actor)?;
    if task["state"] == "done" {
        return Ok(None);
    }
    if task["state"] != "review" || task["pull_request"]["number"].as_u64().is_none() {
        return Err(coded(
            "invalid_state",
            "only a task in review with a pull request can be closed as done",
        ));
    }
    let (number, state) = pull_request(&task, actor)?;
    let report = match state {
        "merged" => json!({"task": id, "state": state}),
        "closed" => json!({"task": id, "state": state, "done": true}),
        _ => {
            return Err(coded(
                "pull_request_open",
                format!("pull request {number} is still open: merge or close it on GitHub first"),
            ))
        }
    };
    call(orchestrator, "task.pull-request", report, actor)?;
    Ok(Some((number, state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_repository_of_github_is_named() {
        assert_eq!(on_github("github/acme/demo.js"), Some("acme/demo.js"));
        for refused in [
            "gitlab/acme/demo",
            "github/acme",
            "github/-acme/demo",
            "github/acme/de mo",
            "github/acme/demo/more",
        ] {
            assert_eq!(on_github(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_branch_is_a_name_git_takes() {
        for good in ["fix", "feat/a-b", "feat/é#1"] {
            assert!(is_branch(good), "{good:?}");
        }
        for bad in ["", "-x", "a b", "a:b", "a..b", "../x", "a/", "a\n"] {
            assert!(!is_branch(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_title_is_the_operators_or_the_tasks() {
        let task = json!({"title": "A search\u{1b}[2J field"});
        assert_eq!(title(Some("  Mine "), &task).unwrap(), "Mine");
        assert!(!title(None, &task).unwrap().contains('\u{1b}'));
        for refused in ["   ", &"x".repeat(MAX_TITLE_CHARS + 1)] {
            assert_eq!(title(Some(refused), &task).unwrap_err().status, 2);
        }
    }

    #[test]
    fn a_refused_push_says_what_to_act_on() {
        for (said, code) in [
            (
                "git@github.com: Permission denied (publickey).",
                "git_key_refused",
            ),
            (
                "ssh: Could not resolve hostname github.com: Name or service not known",
                "github_unreachable",
            ),
            (
                "ssh: connect to host github.com port 22: Connection timed out",
                "github_unreachable",
            ),
            ("Host key verification failed.", "git_host_unknown"),
            (
                "remote: error: GH013: Repository rule violations found",
                "publication_push_refused",
            ),
        ] {
            assert_eq!(push_failure(failed(said)).code, code, "{said}");
        }
        let network = "cannot reach GitHub: curl: (6)".to_string();
        assert_eq!(github_failure("x", network).code, "github_unreachable");
        assert_eq!(
            github_failure("x", "GitHub answered 403: no".into()).code,
            "github_forbidden"
        );
        assert_eq!(
            github_failure("x", "GitHub answered 422: no".into()).code,
            "x"
        );
    }
}
