//! `workspace.*`, `worktree.*` and `route.*` (`spec-spillway-env`, section 5). One branch is one
//! workspace: a worktree, the containers its project starts and a route to them.
//!
//! Requests, repository content and state files are untrusted. Nothing here runs a shell, and
//! only the engine adapter knows which engine it is.

pub(crate) mod approval;
pub mod args;
mod down;
mod events;
mod exec;
mod git;
mod project;
mod read;
pub(crate) mod route;
mod session;
pub(crate) mod store;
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

use crate::engine;
use crate::machine::Machine;
use crate::repo::layout;
use crate::settings::{self, Settings};
use store::{Store, Stored};

pub const COMMANDS: [&str; 11] = [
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

/// `request.command` is one of [`COMMANDS`].
pub async fn run(
    machine: &Machine,
    settings: Settings,
    request: &Request,
    events: &Events,
) -> Result<Output, ContractError> {
    let command = request.command.as_str();
    let args = args::Args::check(request)?;
    let root = layout::root(machine, &settings)?;
    // As the `repo` commands: nothing changes during a migration or on another layout.
    if matches!(
        command,
        "workspace.up" | "workspace.down" | "worktree.remove" | "route.remove" | "project.approve"
    ) {
        layout::check_layout(machine, &settings)?;
    }
    let (Some(state), Some(routes)) = (machine.in_home(STATE_DIR), machine.in_home(ROUTES_DIR))
    else {
        return Err(internal("the home folder of the account is not known"));
    };
    let context = Context {
        machine,
        settings,
        events,
        root,
        store: Store::new(state),
        routes: route::Routes::new(routes),
    };
    match command {
        "project.approve" => approval::approve(
            &context,
            &request.actor,
            args.required("project")?,
            args.text("workspace")?,
            args.text("fingerprint")?,
        ),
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
        other => Err(internal(format!("{other} has no implementation"))),
    }
}
