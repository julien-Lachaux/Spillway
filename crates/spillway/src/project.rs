//! `spillway github` and `spillway project`: link the workstation to GitHub, and put a
//! repository on an environment in steps that can each be run again. The token stays here; an
//! environment only gets a deploy key, added by hand on GitHub.

use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

use serde_json::{json, Map};
use spillway_common::envelope::Event;
use spillway_common::repository::{PreparedKey, Repository, RepositoryList};
use spillway_routing::plain;

use crate::client::{self, Environment, Problem};
pub(crate) use crate::deploy::token;
use crate::deploy::{self, Outcome, Report, Step};
use crate::env::{
    actor, failed, find, finish, of, operator_only, printed, progress, table, usage, Failure, Line,
};
use crate::github;
use crate::github_app;
use crate::mode;

/// Repositories per page of `github repos`: each takes one more call.
const PAGE: usize = 30;
const REVOKE: &str = "To revoke the access on GitHub too: Settings > Applications > \
    Authorized GitHub Apps > Revoke. To remove the app from an account or organisation: \
    Settings > Applications > Installed GitHub Apps > Configure > Uninstall.";

const GITHUB_HELP: &str = "\
spillway github: the link of this workstation to GitHub

Usage: spillway github <command> [--json]

Commands:
  app [--client-id <id>]   show the GitHub App in use, or save the client id of yours;
                           without any, say how to create one
  link [--client-id <id>]  link through your GitHub App: show a code to type on github.com
                           (the app: --client-id, $SPILLWAY_GITHUB_CLIENT_ID, or the
                           saved one)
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
  mode <owner/repo> [standard|sandbox|container] [--image <ref>]
                        how its agents are isolated; with a mode, open the pull request
                        that changes it (container: --image, pinned by digest, unless
                        the project declares one)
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
        ["app"] => {
            line.allow(&["--client-id"], &[])?;
            app(line)
        }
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
            let _lock = github::lock(&deploy::state_folder()?).map_err(failed)?;
            github::forget().map_err(github::failure)?;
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

/// The app in use, once the one given is saved.
fn app(line: &Line) -> Result<String, Failure> {
    let folder = crate::environments::folder().map_err(failed)?;
    if let Some(client_id) = line.value("--client-id") {
        github_app::save(&folder, client_id)?;
        eprintln!("saved: run 'spillway github link' to link through this app");
    }
    let app = github_app::chosen(&folder)?;
    let value = json!({
        "client_id": app.as_ref().map(|a| &a.client_id),
        "from_variable": app.as_ref().is_some_and(|a| a.from_variable),
        "new_app": github_app::NEW_APP,
    });
    Ok(printed(line, &value, || match &app {
        None => format!("no GitHub App is set.\n{}\n", github_app::how_to_create()),
        Some(app) if app.from_variable => format!(
            "GitHub App: {} (from {}, which wins over the saved one)\n",
            app.client_id,
            github_app::VARIABLE
        ),
        Some(app) => format!("GitHub App: {}\n", app.client_id),
    }))
}

fn link(line: &Line) -> Result<String, Failure> {
    let client_id = github_app::to_link(line.value("--client-id"))?;
    // Before showing a code: the token must have somewhere to go.
    github::keychain_ready().map_err(github::failure)?;
    let session = github::device_flow(&client_id, |code, page| {
        eprintln!("Open {page} and type the code {code}");
    })?;
    let login = github::login(&session.access).map_err(failed)?;
    let _lock = github::lock(&deploy::state_folder()?).map_err(failed)?;
    github::store(&session).map_err(github::failure)?;
    Ok(printed(
        line,
        &json!({"linked": true, "login": login}),
        || format!("linked as {login}\n"),
    ))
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
        let Some(full) = repo["full_name"]
            .as_str()
            .filter(|f| deploy::full_name(f).is_ok())
        else {
            continue;
        };
        let private = repo["private"].as_bool() != Some(false);
        let adopted = deploy::holds(&token, full, ".spillway")?;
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
        ["mode", full] => {
            line.allow(&[], &[])?;
            operator_only(&actor())?;
            show_mode(line, full)
        }
        ["mode", full, isolation] => {
            line.allow(&["--image"], &[])?;
            operator_only(&actor())?;
            change_mode(line, full, isolation)
        }
        ["deploy", full] => {
            line.allow(&["--env", "--branch", "--spillway-version"], &[])?;
            operator_only(&actor())?;
            let environment = chosen(line)?;
            run_deploy(line, &environment, deploy::full_name(full)?)
        }
        ["key", full] => {
            line.allow(&["--env"], &["--rotate"])?;
            operator_only(&actor())?;
            key(line, &chosen(line)?, deploy::full_name(full)?)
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
    let all = deploy::deployments()?;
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
    let environment = chosen(line)?;
    let owner = line.value("--owner");
    let private = !line.flag("--public");
    let full = deploy::create(
        &environment,
        owner,
        name,
        private,
        line.value("--spillway-version"),
        &actor(),
        &mut Terminal,
    )?;
    run_deploy(line, &environment, &full)
}

/// A deployment followed at the terminal.
struct Terminal;

impl Report for Terminal {
    fn note(&mut self, message: &str) {
        eprintln!("{message}");
    }

    fn progress(&mut self, event: Event) {
        progress(event);
    }

    fn key_added(&mut self, repository: &str, key: &PreparedKey) -> bool {
        show_key(repository, key);
        added_by_hand()
    }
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

fn run_deploy(line: &Line, environment: &Environment, full: &str) -> Result<String, Failure> {
    let outcome = deploy::deploy(
        environment,
        full,
        line.value("--branch"),
        line.value("--spillway-version"),
        &actor(),
        &mut Terminal,
    )?;
    let workspace = match outcome {
        Outcome::Done(workspace) => workspace,
        Outcome::Undecided(fields) => {
            let value = json!({"repository": full, "env": environment.name, "workspace": null,
                               "undecided": fields});
            return Ok(printed(line, &value, || {
                format!(
                    "deployed {full} on {}, without a first workspace\n\
                     Decide {} in .spillway/project.toml, or in the application (the page of the \
                     project), and merge it. The same command then starts the workspace.\n",
                    environment.name,
                    fields.join(", ")
                )
            }));
        }
        Outcome::Key(_) => {
            return Err(failed(
                "GitHub does not accept the key yet: add it, then run the same command again",
            ))
        }
    };
    let value = json!({"repository": full, "env": environment.name, "workspace": workspace});
    Ok(printed(line, &value, || {
        format!(
            "deployed {full} on {}: {}\n",
            environment.name,
            plain(workspace.url.as_deref().unwrap_or(&workspace.slug))
        )
    }))
}

fn show_mode(line: &Line, full: &str) -> Result<String, Failure> {
    let mode = mode::read(full)?;
    Ok(printed(line, &json!(mode), || {
        let mut said = format!("{}\n", mode.isolation);
        if let Some(image) = &mode.image {
            said += &format!("image: {image}\n");
        }
        if let Some(waiting) = &mode.pending {
            said += &format!("a change waits for a review: {}\n", waiting.url);
        }
        said
    }))
}

fn change_mode(line: &Line, full: &str, isolation: &str) -> Result<String, Failure> {
    let request = mode::change(full, isolation, line.value("--image"))?;
    let value = json!({"repository": full, "isolation": isolation, "pull_request": request});
    Ok(printed(line, &value, || match &request {
        None => format!("already {isolation}: nothing to change\n"),
        Some(request) => format!(
            "merge the pull request to change the mode: {}\n",
            request.url
        ),
    }))
}

/// Active, revoked or absent; with `--rotate`, a new key to add by hand.
fn key(line: &Line, environment: &Environment, full: &str) -> Result<String, Failure> {
    let actor = actor();
    let fail = |p: Problem| of(&environment.name, &p);
    environment.version().map_err(fail)?;
    if line.flag("--rotate") {
        let prepared = deploy::prepare(environment, full, true, &actor)?;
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
