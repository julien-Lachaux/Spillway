//! `spillway github` and `spillway project`: link the workstation to GitHub, and put a
//! repository on an environment in steps that can each be run again. The token stays here; an
//! environment only gets a deploy key, added by hand on GitHub.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map};
use spillway_common::repository::{PreparedKey, Repository, RepositoryList};
use spillway_common::request::Actor;
use spillway_common::workspace::Workspace;
use spillway_routing::plain;

use crate::client::{self, Environment, Problem};
use crate::env::{
    actor, failed, find, finish, of, operator_only, printed, progress, table, usage, Failure, Line,
};
use crate::environments;
use crate::github::{self, Token};

const CLIENT_ID: &str = "SPILLWAY_GITHUB_CLIENT_ID";
/// The public client id of Spillway's GitHub App, built into the binary: it is not a secret.
/// Empty until the app is registered (docs/projects.md).
const APP_CLIENT_ID: &str = "";
const FIRST_BRANCH: &str = "first-workspace";
/// Repositories per page of `github repos`: each takes one more call.
const PAGE: usize = 30;
const REVOKE: &str = "To revoke the access on GitHub too: Settings > Applications > \
    Authorized GitHub Apps > Revoke. To remove the app from an account or organisation: \
    Settings > Applications > Installed GitHub Apps > Configure > Uninstall.";

const GITHUB_HELP: &str = "\
spillway github: the link of this workstation to GitHub

Usage: spillway github <command> [--json]

Commands:
  link [--client-id <id>]  link through a GitHub App: show a code to type on github.com
                           (the app: --client-id, $SPILLWAY_GITHUB_CLIENT_ID, or the
                           one built into this binary, if any)
  status                   check the link
  unlink                   erase the tokens here and say how to revoke them; deploy keys stay
  repos [--page <n>]       repositories the app has access to, and whether each has .spillway/

The tokens are kept in the system keychain, renewed when they expire, and never printed.
";

const PROJECT_HELP: &str = "\
spillway project: put a repository on an environment

Usage: spillway project <command> [--json]

Commands:
  create <name> --env <env> [--owner <org>] [--public]
                        new repository (private unless --public), then deploy
  deploy <owner/repo> --env <env> [--branch <name>]
                        adopt Spillway if needed, deploy key, clone, first workspace
  key <owner/repo> --env <env> [--rotate]
                        state of the deploy key: active, revoked or absent; --rotate
                        makes a new one
  ls                    deployments and the step each one stopped at

Options of create and deploy:
  --spillway-version <x.y.z>  version pinned by 'spillway-project init' (default: this one)
  --branch <name>             branch of the first workspace (default: first-workspace)

A deployment that stops is run again with the same command: the repository, the adoption
and the deploy key are not made twice.

Exit status: 0 done, 1 failure or a step left to do, 2 invalid usage,
3 incompatible contract, 4 environment unreachable.
";

pub fn github(args: impl Iterator<Item = OsString>) -> ExitCode {
    finish(args, GITHUB_HELP, run_github)
}

pub fn project(args: impl Iterator<Item = OsString>) -> ExitCode {
    finish(args, PROJECT_HELP, run_project)
}

fn run_github(line: &Line) -> Result<String, Failure> {
    let words: Vec<&str> = line.words.iter().map(String::as_str).collect();
    operator_only(&actor())?;
    match words[..] {
        ["link"] => {
            line.allow(&["--client-id"], &[])?;
            link(line)
        }
        ["status"] => {
            line.allow(&[], &[])?;
            let token = token()?;
            let login = github::login(&token).map_err(failed)?;
            Ok(printed(
                line,
                &json!({"linked": true, "login": login}),
                || format!("linked as {login}\n"),
            ))
        }
        ["unlink"] => {
            line.allow(&[], &[])?;
            let _lock = github::lock(&state_folder()?).map_err(failed)?;
            github::forget().map_err(failed)?;
            let value = json!({"linked": false, "revoke": REVOKE});
            Ok(printed(line, &value, || {
                format!("unlinked: the tokens are erased here, deploy keys stay.\n{REVOKE}\n")
            }))
        }
        ["repos"] => {
            line.allow(&["--page"], &[])?;
            repos(line)
        }
        _ => Err(usage("unknown command (see 'spillway github --help')")),
    }
}

fn link(line: &Line) -> Result<String, Failure> {
    let from_environment = std::env::var(CLIENT_ID).ok();
    let client_id = client_id(line.value("--client-id"), from_environment, APP_CLIENT_ID)
        .ok_or_else(|| {
            usage(format!(
                "give the client id of your GitHub App (device flow enabled): \
                 --client-id or ${CLIENT_ID}"
            ))
        })?;
    let session = github::device_flow(&client_id, |code, page| {
        eprintln!("Open {page} and type the code {code}");
    })
    .map_err(failed)?;
    let login = github::login(&session.access).map_err(failed)?;
    let _lock = github::lock(&state_folder()?).map_err(failed)?;
    github::store(&session).map_err(failed)?;
    Ok(printed(
        line,
        &json!({"linked": true, "login": login}),
        || format!("linked as {login}\n"),
    ))
}

/// A GitHub owner or repository name, safe in a URL path and as a folder.
/// The app to link through: the option, else the variable, else the built-in id. An empty variable
/// is an unset one; a malformed value is refused, never replaced by the next.
fn client_id(option: Option<&str>, variable: Option<String>, built_in: &str) -> Option<String> {
    option
        .map(str::to_string)
        .or(variable.filter(|id| !id.is_empty()))
        .or_else(|| Some(built_in.to_string()))
        .filter(|id| is_name(id))
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && !text.starts_with(['-', '.'])
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn full_name(text: &str) -> Result<&str, Failure> {
    match text.split_once('/') {
        Some((owner, repo)) if is_name(owner) && is_name(repo) && !repo.ends_with(".git") => {
            Ok(text)
        }
        _ => Err(usage("expected <owner>/<repo>")),
    }
}

/// Whether the default branch of the repository holds `path`.
fn holds(token: &Token, full: &str, path: &str) -> Result<bool, Failure> {
    let answer = github::get(token, &format!("/repos/{full}/contents/{path}")).map_err(failed)?;
    match answer.status {
        200 => Ok(true),
        404 => Ok(false),
        _ => Err(failed(answer.why())),
    }
}

fn repos(line: &Line) -> Result<String, Failure> {
    let page: u32 = match line.value("--page") {
        None => 1,
        Some(n) => n
            .parse()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| usage("--page needs a number"))?,
    };
    let token = token()?;
    let installations = github::installations(&token).map_err(failed)?;
    if installations.is_empty() {
        eprintln!("spillway: the app is installed nowhere: install it from its page on GitHub");
    }
    let mut all = github::repositories(&token, &installations).map_err(failed)?;
    // Last pushed first.
    all.sort_by_key(|r| {
        let text = |key: &str| r[key].as_str().unwrap_or_default().to_string();
        (std::cmp::Reverse(text("pushed_at")), text("full_name"))
    });
    let start = (page as usize - 1).saturating_mul(PAGE);
    let list: Vec<_> = all.iter().skip(start).take(PAGE).collect();
    let mut rows = Vec::new();
    let mut values = Vec::new();
    for repo in list {
        let Some(full) = repo["full_name"].as_str().filter(|f| full_name(f).is_ok()) else {
            continue;
        };
        let private = repo["private"].as_bool() != Some(false);
        let adopted = holds(&token, full, ".spillway")?;
        rows.push(vec![
            full.to_string(),
            if private { "private" } else { "public" }.into(),
            if adopted { "yes" } else { "no" }.into(),
        ]);
        values.push(json!({"repository": full, "private": private, "spillway": adopted}));
    }
    if all.len() > start.saturating_add(PAGE) {
        eprintln!(
            "spillway: more repositories: --page {}",
            page.saturating_add(1)
        );
    }
    Ok(printed(line, &json!({"repositories": values}), || {
        table(&["REPOSITORY", "VISIBILITY", ".SPILLWAY"], &rows)
    }))
}

/// The next step of a deployment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Adopt,
    Key,
    Clone,
    Workspace,
    Done,
}

impl Step {
    fn as_str(self) -> &'static str {
        match self {
            Self::Adopt => "adopt",
            Self::Key => "key",
            Self::Clone => "clone",
            Self::Workspace => "workspace",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Deployment {
    repository: String,
    env: String,
    next: Step,
}

/// The GitHub token of the link, renewed if it has expired.
pub(crate) fn token() -> Result<Token, Failure> {
    github::linked(&state_folder()?).map_err(failed)
}

fn state_folder() -> Result<PathBuf, Failure> {
    let absolute = |var: &str| {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|h| h.join(".local/state")))
        .map(|base| base.join("spillway/client"))
        .ok_or_else(|| failed("cannot find the state folder: set HOME"))
}

fn deployments() -> Result<BTreeMap<String, Deployment>, Failure> {
    let path = state_folder()?.join("deployments.json");
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| failed("the list of deployments is damaged: remove deployments.json")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(failed(format!("cannot read the deployments: {e}"))),
    }
}

fn save(deployment: &Deployment) -> Result<(), Failure> {
    let mut all = deployments()?;
    let key = format!("{}@{}", deployment.repository, deployment.env);
    all.insert(key, deployment.clone());
    let text = serde_json::to_string(&all).map_err(|e| failed(e.to_string()))?;
    environments::write_private(&state_folder()?.join("deployments.json"), &text).map_err(failed)
}

fn run_project(line: &Line) -> Result<String, Failure> {
    let words: Vec<&str> = line.words.iter().map(String::as_str).collect();
    match words[..] {
        ["ls"] => {
            line.allow(&[], &[])?;
            list(line)
        }
        ["create", name] => {
            line.allow(
                &["--env", "--owner", "--branch", "--spillway-version"],
                &["--public"],
            )?;
            create(line, name)
        }
        ["deploy", full] => {
            line.allow(&["--env", "--branch", "--spillway-version"], &[])?;
            operator_only(&actor())?;
            let environment = chosen(line)?;
            deploy(line, &environment, full_name(full)?)
        }
        ["key", full] => {
            line.allow(&["--env"], &["--rotate"])?;
            operator_only(&actor())?;
            key(line, &chosen(line)?, full_name(full)?)
        }
        _ => Err(usage("unknown command (see 'spillway project --help')")),
    }
}

fn chosen(line: &Line) -> Result<Environment, Failure> {
    let name = line
        .value("--env")
        .ok_or_else(|| usage("give --env <name>"))?;
    find(name)
}

fn list(line: &Line) -> Result<String, Failure> {
    let all = deployments()?;
    let state = |next: Step| {
        if next == Step::Done {
            "deployed".to_string()
        } else {
            format!("deployment incomplete, next step: {}", next.as_str())
        }
    };
    let rows: Vec<_> = all
        .values()
        .map(|d| vec![d.repository.clone(), d.env.clone(), state(d.next)])
        .collect();
    let values: Vec<_> = all.values().collect();
    Ok(printed(line, &json!({"deployments": values}), || {
        table(&["REPOSITORY", "ENVIRONMENT", "STATE"], &rows)
    }))
}

fn create(line: &Line, name: &str) -> Result<String, Failure> {
    operator_only(&actor())?;
    if !is_name(name) || name.ends_with(".git") {
        return Err(usage("refused repository name"));
    }
    let owner = line.value("--owner");
    if owner.is_some_and(|o| !is_name(o)) {
        return Err(usage("refused owner name"));
    }
    let environment = chosen(line)?;
    // Before creating anything: the environment must be able to take it.
    environment
        .version()
        .map_err(|p| of(&environment.name, &p))?;
    let token = token()?;
    let login = github::login(&token).map_err(failed)?;
    let full = format!("{}/{name}", owner.unwrap_or(&login));
    let known = deployments()?.contains_key(&format!("{full}@{}", environment.name));
    if !known {
        let org = owner.filter(|o| !o.eq_ignore_ascii_case(&login));
        let answer =
            github::create_repository(&token, org, name, !line.flag("--public")).map_err(failed)?;
        let by_hand = format!("spillway project deploy {full} --env {}", environment.name);
        match answer.status {
            201 => eprintln!("created github.com/{full}"),
            422 => {
                return Err(failed(format!(
                    "the name may already be taken ({}). To use that repository: {by_hand}",
                    answer.why(),
                )))
            }
            403 | 404 => {
                return Err(failed(format!(
                    "GitHub refuses the creation ({}).\nCreate the repository on \
                     https://github.com/new, give the app access to it, then link it:\n  {by_hand}",
                    answer.why()
                )))
            }
            _ => return Err(failed(answer.why())),
        }
        save(&Deployment {
            repository: full.clone(),
            env: environment.name.clone(),
            next: Step::Adopt,
        })?;
        check_access(&token, &full);
    }
    deploy(line, &environment, &full)
}

/// Say so when the app has no access to a repository just created. Only advice: an error of
/// the check stops nothing.
fn check_access(token: &Token, full: &str) {
    let found = github::installations(token).and_then(|installations| {
        let repositories = github::repositories(token, &installations)?;
        Ok((installations, repositories))
    });
    let Ok((installations, repositories)) = found else {
        return;
    };
    let listed = |r: &serde_json::Value| {
        r["full_name"]
            .as_str()
            .is_some_and(|n| n.eq_ignore_ascii_case(full))
    };
    if repositories.iter().any(listed) {
        return;
    }
    let owner = full.split('/').next().unwrap_or_default();
    let settings = installations
        .iter()
        .find(|i| i.account.eq_ignore_ascii_case(owner))
        .and_then(|i| i.settings.as_deref());
    eprintln!(
        "The app has no access to {full} yet. Give it access: {}",
        settings.unwrap_or("install the app on this account, from its page on GitHub")
    );
}

/// `repo.prepare`, and the key shown when GitHub does not accept it yet.
fn prepare(
    environment: &Environment,
    full: &str,
    rotate: bool,
    actor: &Actor,
) -> Result<PreparedKey, Failure> {
    let mut args = Map::from_iter([(
        "url".to_string(),
        json!(format!("git@github.com:{full}.git")),
    )]);
    if rotate {
        args.insert("rotate".into(), json!(true));
    }
    let fail = |p: Problem| of(&environment.name, &p);
    let data = environment
        .read("repo.prepare", args, actor)
        .map_err(fail)?;
    client::typed(data).map_err(fail)
}

fn show_key(full: &str, key: &PreparedKey) {
    if let Some(old) = &key.old_fingerprint {
        eprintln!("Delete the old key on GitHub: {}", plain(old));
    }
    eprintln!(
        "Add this deploy key, with write access, at https://github.com/{full}/settings/keys/new\n\
         Title: {}\nFingerprint: {}\n{}",
        plain(&key.key_title),
        plain(&key.fingerprint),
        plain(&key.public_key)
    );
}

/// Wait at the terminal for the operator to have added the key.
fn added_by_hand() -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    eprint!("Press Enter once the key is added: ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut answer)
        .is_ok_and(|n| n > 0)
}

/// Run `git` or `spillway-project` in the temporary clone. The error holds its last words.
fn tool(program: &str, args: &[&str], folder: Option<&Path>) -> Result<(), String> {
    let mut command = Command::new(program);
    if program == "git" {
        // The repository must not run a script of its own on the workstation.
        command.args(["-c", "core.hooksPath=/dev/null"]);
    }
    command.args(args);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    let output = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut said = String::from_utf8_lossy(&output.stderr).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stdout));
    let lines: Vec<_> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    let last = lines[lines.len().saturating_sub(5)..].join(" | ");
    Err(plain(&last.chars().take(600).collect::<String>()))
}

/// A folder for clones of private repositories: closed to other accounts.
fn private_folder(folder: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// `spillway-project init` in a temporary clone, committed and pushed with the operator's own
/// Git access. The token is not given to Git.
fn adopt(full: &str, version: &str) -> Result<(), Failure> {
    let folder = state_folder()?.join("adopt").join(full.replace('/', "--"));
    if folder.exists() {
        std::fs::remove_dir_all(&folder).map_err(|e| failed(format!("cannot clean up: {e}")))?;
    }
    if let Some(parent) = folder.parent() {
        private_folder(parent).map_err(|e| failed(e.to_string()))?;
    }
    let target = folder
        .to_str()
        .ok_or_else(|| failed("the state folder has an unusual name"))?;
    let url = format!("git@github.com:{full}.git");
    tool(
        "git",
        &["clone", "--quiet", "--depth", "1", "--", &url, target],
        None,
    )
    .map_err(|why| failed(format!("cannot clone with your Git access: {why}")))?;
    tool(
        "spillway-project",
        &["init", "--version", version, "--project-dir", target],
        Some(&folder),
    )
    .map_err(|why| failed(format!("spillway-project init failed: {why}")))?;
    let message = format!("chore: adopt Spillway {version}");
    tool("git", &["add", "--all"], Some(&folder))
        .and_then(|()| tool("git", &["commit", "--quiet", "-m", &message], Some(&folder)))
        .map_err(|why| failed(format!("cannot commit: {why}")))?;
    tool("git", &["push", "--quiet", "origin", "HEAD"], Some(&folder)).map_err(|why| {
        let lower = why.to_ascii_lowercase();
        if lower.contains("protected branch") || lower.contains("gh006") {
            failed(format!(
                "the default branch is protected. The commit is in {target}: push it to a \
                 branch, merge its pull request, then run the command again"
            ))
        } else {
            failed(format!("cannot push: {why}"))
        }
    })?;
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

fn deploy(line: &Line, environment: &Environment, full: &str) -> Result<String, Failure> {
    let actor = actor();
    let fail = |p: Problem| of(&environment.name, &p);
    let version = line
        .value("--spillway-version")
        .unwrap_or_else(|| spillway_common::version());
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(usage("--spillway-version takes x.y.z"));
    }
    environment.version().map_err(fail)?;
    let token = token()?;
    let repo = github::get(&token, &format!("/repos/{full}")).map_err(failed)?;
    if repo.status == 404 {
        return Err(failed(format!(
            "github.com/{full} does not exist, is not visible to you, or the app has no \
             access to it: give it access, then run the command again"
        )));
    }
    if repo.status != 200 {
        return Err(failed(repo.why()));
    }
    if repo.body["permissions"]["admin"].as_bool() != Some(true) {
        return Err(failed(format!(
            "your account has no administration right on {full}: it cannot add a deploy key"
        )));
    }
    let mut deployment = Deployment {
        repository: full.into(),
        env: environment.name.clone(),
        next: Step::Adopt,
    };
    // What is done is read from where it is, so a step is never trusted to a file alone.
    save(&deployment)?;
    if holds(&token, full, ".spillway/lock.toml")? {
        eprintln!("Spillway is already adopted");
    } else {
        eprintln!("adopting Spillway {version}");
        adopt(full, version)?;
    }

    deployment.next = Step::Key;
    save(&deployment)?;
    let mut prepared = prepare(environment, full, false, &actor)?;
    if !prepared.read {
        show_key(full, &prepared);
        if added_by_hand() {
            prepared = prepare(environment, full, false, &actor)?;
        }
        if !prepared.read {
            return Err(failed(
                "GitHub does not accept the key yet: add it, then run the same command again",
            ));
        }
    }

    deployment.next = Step::Clone;
    save(&deployment)?;
    eprintln!("cloning on {}", environment.name);
    let args = Map::from_iter([(
        "url".to_string(),
        json!(format!("git@github.com:{full}.git")),
    )]);
    let data = environment
        .long("repo.clone", args, &actor, progress)
        .map_err(fail)?;
    let cloned: Repository = client::typed(data).map_err(fail)?;
    if cloned.key.access.is_some_and(|a| a.write == Some(false)) {
        return Err(failed(
            "the deploy key cannot write: delete it on GitHub, add it again with write access, \
             then run the same command",
        ));
    }

    deployment.next = Step::Workspace;
    save(&deployment)?;
    let branch = line.value("--branch").unwrap_or(FIRST_BRANCH);
    let args = Map::from_iter([
        ("repo".to_string(), json!(cloned.project)),
        ("branch".to_string(), json!(branch)),
    ]);
    let data = environment
        .long("workspace.up", args, &actor, progress)
        .map_err(|problem| {
            let mut failure = fail(problem);
            failure.message = format!(
                "the first workspace does not start. {}\nThe rest is done; run the same command \
                 again once it is fixed.",
                failure.message
            );
            failure
        })?;
    let workspace: Workspace = client::typed(data).map_err(fail)?;
    deployment.next = Step::Done;
    save(&deployment)?;
    client::refresh(environment, &actor);
    let value = json!({"repository": full, "env": environment.name, "workspace": workspace});
    Ok(printed(line, &value, || {
        format!(
            "deployed {full} on {}: {}\n",
            environment.name,
            plain(workspace.url.as_deref().unwrap_or(&workspace.slug))
        )
    }))
}

/// Active, revoked or absent; with `--rotate`, a new key to add by hand.
fn key(line: &Line, environment: &Environment, full: &str) -> Result<String, Failure> {
    let actor = actor();
    let fail = |p: Problem| of(&environment.name, &p);
    environment.version().map_err(fail)?;
    if line.flag("--rotate") {
        let prepared = prepare(environment, full, true, &actor)?;
        show_key(full, &prepared);
        let value = json!(prepared);
        return Ok(printed(line, &value, || {
            format!("new key made: check it with 'spillway project key {full}' once added\n")
        }));
    }
    let data = environment
        .read("repo.list", Map::new(), &actor)
        .map_err(fail)?;
    let list: RepositoryList = client::typed(data).map_err(fail)?;
    let wanted = format!("github/{full}");
    let found = list
        .repositories
        .iter()
        .find(|r| r.remote.eq_ignore_ascii_case(&wanted));
    let state = match found {
        None => "absent",
        Some(found) => {
            let args = Map::from_iter([("project".to_string(), json!(found.project))]);
            let data = environment.read("repo.check", args, &actor).map_err(fail)?;
            let checked: Repository = client::typed(data).map_err(fail)?;
            match checked.key.access.and_then(|a| a.read) {
                Some(true) => "active",
                Some(false) => "revoked",
                None => "unknown (GitHub cannot be reached from there)",
            }
        }
    };
    let value = json!({"repository": full, "env": environment.name, "key": state});
    Ok(printed(line, &value, || format!("{state}\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_id_is_the_option_then_the_variable_then_the_built_in_one() {
        let pick = |option, variable: Option<&str>, built_in| {
            client_id(option, variable.map(String::from), built_in)
        };
        assert_eq!(pick(Some("a"), Some("b"), "c").as_deref(), Some("a"));
        assert_eq!(pick(None, Some("b"), "c").as_deref(), Some("b"));
        assert_eq!(pick(None, None, "c").as_deref(), Some("c"));
        assert_eq!(pick(None, Some(""), "c").as_deref(), Some("c"));
        // Nothing built in: the operator has to give it.
        assert_eq!(pick(None, None, ""), None);
        assert_eq!(pick(None, Some(""), ""), None);
        // A malformed value never falls back to the built-in one.
        assert_eq!(pick(Some("a b"), None, "c"), None);
        assert_eq!(pick(None, Some("a b"), "c"), None);
        // What gets written in the constant must be usable.
        assert!(APP_CLIENT_ID.is_empty() || is_name(APP_CLIENT_ID));
    }
}
