//! `workspace.*`, `worktree.*` and `route.*` (`spec-spillway-env`, section 5). One branch is one
//! workspace: a worktree, the containers its project starts and a route to them.
//!
//! Requests, repository content and state files are untrusted. Nothing here runs a shell, and
//! only the engine adapter knows which engine it is.

mod agent;
mod application;
pub(crate) mod approval;
pub mod args;
mod changes;
mod commit;
pub mod contained;
mod coverage;
mod declared;
mod down;
mod env_file;
mod events;
pub(crate) mod exec;
pub mod git;
mod instructions;
mod project;
pub mod provider;
mod read;
pub(crate) mod route;
mod rule_run;
mod run_settings;
mod sandboxed;
mod scope;
mod session;
pub(crate) mod store;
mod tests_here;
mod tests_run;
mod text;
mod up;
mod worktree;

use std::path::PathBuf;

use serde::Serialize;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::Request;
use spillway_common::workspace::{ContainerUsage, LogEntry, Route, Workspace, Worktree};
use spillway_engine::workspace::Scope;
use spillway_engine::{ContainerEngine, EngineError, NetworkName, WorkspaceNames};

pub use events::Events;
pub use scope::Covered;

use crate::engine;
use crate::machine::Machine;
use crate::repo::layout;
use crate::settings::{self, Settings};
use store::{Store, Stored};

pub const COMMANDS: [&str; 25] = [
    "project.review",
    "project.approve",
    "workspace.list",
    "workspace.show",
    "workspace.up",
    "workspace.down",
    "workspace.stats",
    "workspace.logs",
    "worktree.list",
    "worktree.remove",
    "route.list",
    "route.remove",
    "agent.start",
    "agent.show",
    "agent.stop",
    "agent.logs",
    "workspace.changes",
    "provider.check",
    "project.definition",
    "project.run-settings",
    "workspace.tests-start",
    "workspace.tests-show",
    "project.refs",
    "rule.start",
    "rule.show",
];

pub(crate) const STATE_DIR: &str = ".local/state/spillway";
pub(crate) const ROUTES_DIR: &str = ".config/spillway/traefik/routes";

pub fn handles(command: &str) -> bool {
    COMMANDS.contains(&command)
}

/// What a command answers.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Output {
    Workspaces {
        workspaces: Vec<Workspace>,
    },
    Workspace(Box<Workspace>),
    Approval(approval::Approval),
    Review(approval::Review),
    Down(down::Removal),
    Stats {
        containers: Vec<ContainerUsage>,
    },
    Logs {
        lines: Vec<LogEntry>,
        hook_output: Vec<String>,
    },
    Worktrees {
        worktrees: Vec<Worktree>,
    },
    WorktreeRemoved {
        path: String,
    },
    Routes {
        routes: Vec<Route>,
    },
    RouteRemoved {
        removed: Vec<Route>,
    },
    Agent(Box<agent::AgentStatus>),
    Definition(Box<declared::ProjectDefinition>),
    RunSettings(Box<run_settings::RunSettings>),
    Tests(Box<tests_run::TestsStatus>),
    Refs(rule_run::Refs),
    Rule(Box<rule_run::RuleStatus>),
    AgentLogs {
        lines: Vec<String>,
    },
    Changes(changes::Changes),
    Providers {
        providers: Vec<provider::ProviderState>,
    },
}

/// What every command works with.
struct Context<'a> {
    machine: &'a Machine,
    settings: Settings,
    events: &'a Events,
    root: PathBuf,
    store: Store,
    routes: route::Routes,
}

fn runtime(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

fn engine_error(error: EngineError) -> ContractError {
    runtime(error.to_string()).detail("engine_error", error.variant())
}

fn internal(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::Internal, message)
}

impl Context<'_> {
    fn engine(&self) -> Result<Box<dyn ContainerEngine>, ContractError> {
        engine::build(self.machine, &self.settings)
    }

    fn engine_for_changes(&self) -> Result<Box<dyn ContainerEngine>, ContractError> {
        engine::build_for_changes(self.machine, &self.settings)
    }

    fn edge(&self) -> &str {
        self.settings
            .get(settings::EDGE_NETWORK)
            .unwrap_or(engine::DEFAULT_EDGE_NETWORK)
    }

    /// What belongs to the workspace `slug`, every other stored one taken into account.
    fn scope(&self, slug: &str, stored: &Stored) -> Result<Scope, ContractError> {
        let names = WorkspaceNames::new(slug).map_err(engine_error)?;
        let others: Vec<WorkspaceNames> = stored
            .slugs()
            .filter(|other| *other != slug)
            .filter_map(|other| WorkspaceNames::new(other).ok())
            .collect();
        let edge = NetworkName::new(self.edge()).map_err(engine_error)?;
        Scope::new(names, &others, edge).map_err(engine_error)
    }
}

fn context<'a>(
    machine: &'a Machine,
    settings: Settings,
    events: &'a Events,
) -> Result<Context<'a>, ContractError> {
    let root = layout::root(machine, &settings)?;
    let (Some(state), Some(routes)) = (machine.in_home(STATE_DIR), machine.in_home(ROUTES_DIR))
    else {
        return Err(internal("the home folder of the account is not known"));
    };
    Ok(Context {
        machine,
        settings,
        events,
        root,
        store: Store::new(state),
        routes: route::Routes::new(routes),
    })
}

/// The process that watches an agent session, started by `agent.start`.
pub async fn supervise(
    machine: &Machine,
    settings: Settings,
    slug: &str,
) -> Result<(), ContractError> {
    let events = Events::new(false);
    agent::supervise(&context(machine, settings, &events)?, slug).await
}

/// The process that watches a test run, started by `workspace.tests-start`.
pub async fn supervise_tests(
    machine: &Machine,
    settings: Settings,
    slug: &str,
) -> Result<(), ContractError> {
    let events = Events::new(false);
    tests_run::supervise(&context(machine, settings, &events)?, slug).await
}

/// The process that watches the run of a rule, started by `rule.start`.
pub async fn supervise_rule(
    machine: &Machine,
    settings: Settings,
    id: &str,
) -> Result<(), ContractError> {
    let events = Events::new(false);
    rule_run::supervise(&context(machine, settings, &events)?, id).await
}

/// Commands that run code of a project or an agent. The operator account, which the approvals
/// belong to, runs none (operator decision, 2026-12-26).
fn refuse_operator_account(machine: &Machine, settings: &Settings) -> Result<(), ContractError> {
    let name = approval::operator_user(settings);
    match machine.account(name) {
        Some(account) if Some(account.uid) == machine.uid => Err(ContractError::new(
            ErrorCode::NotPermitted,
            format!(
                "{name} is the operator account: agents and project commands do not run under it"
            ),
        )),
        _ => Ok(()),
    }
}

/// `request.command` is one of [`COMMANDS`].
pub async fn run(
    machine: &Machine,
    settings: Settings,
    request: &Request,
    events: &Events,
) -> Result<Output, ContractError> {
    let command = request.command.as_str();
    let args = args::Args::check(request)?;
    // As the `repo` commands: nothing changes during a migration or on another layout.
    if matches!(
        command,
        "workspace.up"
            | "workspace.down"
            | "worktree.remove"
            | "route.remove"
            | "project.approve"
            | "agent.start"
            | "workspace.tests-start"
            | "rule.start"
    ) {
        layout::check_layout(machine, &settings)?;
    }
    if matches!(
        command,
        "workspace.up" | "workspace.down" | "agent.start" | "workspace.tests-start" | "rule.start"
    ) {
        refuse_operator_account(machine, &settings)?;
    }
    let context = context(machine, settings, events)?;
    match command {
        "project.approve" => approval::approve(&context, request, &args),
        "project.review" => approval::review(&context, &args),
        "workspace.list" => read::list(&context, args.text("project")?).await,
        "workspace.show" => read::show(&context, args.required("slug")?).await,
        "workspace.stats" => read::stats(&context, args.required("slug")?).await,
        "workspace.logs" => {
            let slug = args.required("slug")?;
            read::logs(&context, slug, args.text("container")?, args.tail()?).await
        }
        "workspace.up" => {
            session::check_up(&context, args.required("repo")?, args.required("branch")?).await?;
            let input = up::Input {
                repo: args.required("repo")?,
                branch: args.required("branch")?,
                base: args.text("base")?,
                actor: request.actor.to_string(),
            };
            up::run(&context, &input).await
        }
        "workspace.down" => {
            let slug = args.required("slug")?;
            session::check_down(&context, slug).await?;
            down::run(&context, slug, args.flag("force")?).await
        }
        "worktree.list" => worktree::list(&context, args.text("project")?).await,
        "worktree.remove" => {
            worktree::remove(&context, args.required("path")?, args.flag("force")?).await
        }
        "route.list" => worktree::routes(&context, args.flag("probe")?).await,
        "route.remove" => worktree::remove_route(&context, args.required("address")?),
        "agent.start" => agent::start(&context, request, args.required("slug")?).await,
        "agent.show" => agent::show(&context, args.required("slug")?),
        "agent.stop" => agent::stop(&context, request, args.required("slug")?).await,
        "agent.logs" => agent::logs(&context, args.required("slug")?, args.tail()?).await,
        "workspace.changes" => {
            changes::run(&context, args.required("slug")?, args.required("base")?).await
        }
        "project.definition" => {
            let fetch = args.flag("fetch")?;
            declared::run(
                &context,
                args.required("project")?,
                args.text("base")?,
                fetch,
            )
            .await
        }
        "project.run-settings" => {
            run_settings::show(&context, args.required("project")?, args.text("base")?).await
        }
        "workspace.tests-start" => {
            let slug = args.required("slug")?;
            tests_run::start(&context, request, slug, args.required("base")?).await
        }
        "workspace.tests-show" => tests_run::show(&context, args.required("slug")?, args.tail()?),
        "project.refs" => rule_run::refs(&context, args.required("project")?).await,
        "rule.start" => {
            let asked = rule_run::Asked {
                project: args.required("project")?,
                rule: args.required("rule")?,
                base: args.required("base")?,
                commit: args.required("commit")?,
                id: args.required("id")?,
            };
            rule_run::start(&context, request, &asked).await
        }
        "rule.show" => rule_run::show(&context, args.required("id")?, args.tail()?),
        "provider.check" => {
            provider::check(&context, args.flag("test")?, args.text("provider")?).await
        }
        other => Err(internal(format!("{other} has no implementation"))),
    }
}
