//! The actions. Each one passes the gate of [`App::usable`] first: nothing is sent to an
//! environment that does not answer now, whatever the view shows.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway::client::{self, Environment};
use spillway::deploy;
use spillway::environments::{self, Entry, LOCAL};
use spillway::failure::usage;
use spillway::moving::{self, Stopped};
use spillway::transport::Program;
use spillway::versions::is_update;
use spillway_common::environment::{Check, EnvironmentInfo, Kind as EnvironmentKind};
use spillway_common::identity::IdentityStatus;
use spillway_common::repository::{PreparedKey, Repository};
use spillway_common::workspace::{Route, Workspace};
use spillway_routing::plain;
use spillway_ui_data::{projects, Event, Fact, Kind};

use crate::app::{lock, now, App};
use crate::dispatch::Save;
use crate::github_repository::on_github;
use crate::reads::Configuration;
use crate::snapshots::{ask, revoked_keys, time};
use crate::{open, settings, CommandError, Fleet};

/// What `task.create` takes, and the orchestrator that gets it. The values are checked there.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewTask {
    #[serde(skip_serializing)]
    orchestrator: String,
    project: String,
    title: String,
    /// `task_type` from the view: the shell cannot name an argument `type`.
    #[serde(rename(serialize = "type", deserialize = "task_type"))]
    kind: String,
    instructions: String,
    level: u32,
    agent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<Card>,
}

/// The Trello card a new task is linked to.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Card {
    id: String,
    title: String,
    list: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum KeyState {
    Active,
    Revoked,
    Unknown,
}

#[derive(Debug, Serialize)]
pub(crate) struct KeyCheck {
    state: KeyState,
}

#[derive(Debug, Serialize)]
pub(crate) struct PublicKey {
    title: String,
    public_key: String,
}

/// Workspaces at once on the workstation, as `spillway env set-limit` bounds them.
const LOCAL_WORKSPACES_MAX: u32 = 16;

/// What an environment did with a `environment.request-*` command.
#[derive(Debug, Serialize)]
pub(crate) struct Asked {
    /// The environment has taken the request and has not applied it yet.
    pending: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct LatestRelease {
    /// `None`: no release is published.
    latest: Option<String>,
}

impl<F: Fleet> App<F> {
    /// One command that changes something on an environment.
    fn env_action(
        &self,
        environment: &str,
        command: &str,
        args: &[(&str, &str)],
    ) -> Result<Value, CommandError> {
        let args = args
            .iter()
            .map(|(name, value)| (name.to_string(), Value::from(*value)))
            .collect();
        self.env_request(environment, command, args)
    }

    pub(crate) fn env_request(
        &self,
        environment: &str,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, CommandError> {
        self.usable(environment)?;
        let done = self.fleet.call(environment, Program::Env, command, args);
        // Even a failure may have changed something.
        self.changed();
        Ok(done?)
    }

    /// `workspace.up`: a new workspace, or an existing one started again. Answers with its slug.
    pub(crate) fn workspace_up(
        &self,
        environment: &str,
        project: &str,
        branch: &str,
        base: Option<&str>,
    ) -> Result<String, CommandError> {
        let mut args = vec![("repo", project), ("branch", branch)];
        if let Some(base) = base.filter(|b| !b.is_empty()) {
            args.push(("base", base));
        }
        let data = self.env_action(environment, "workspace.up", &args)?;
        let workspace: Workspace = client::typed(data)?;
        Ok(workspace.slug)
    }

    /// `workspace.down`, never with `force`.
    pub(crate) fn workspace_down(&self, environment: &str, slug: &str) -> Result<(), CommandError> {
        self.env_action(environment, "workspace.down", &[("slug", slug)])?;
        Ok(())
    }

    /// The URL is read from the environment now: the view never gives one.
    pub(crate) fn workspace_open(&self, environment: &str, slug: &str) -> Result<(), CommandError> {
        self.usable(environment)?;
        let args = Map::from_iter([("slug".to_string(), Value::from(slug))]);
        let workspace: Workspace = ask(&self.fleet, environment, "workspace.show", args, None)?;
        let url = workspace
            .url
            .ok_or_else(|| CommandError::new("no_url", "this workspace has no URL"))?;
        if !open::is_web_address(&url) {
            return Err(CommandError::new(
                "invalid_url",
                "the URL of this workspace is not a plain web address",
            ));
        }
        self.fleet
            .open_url(&url)
            .map_err(|why| CommandError::new("failed", why))
    }

    /// `worktree.remove`, never with `force`.
    pub(crate) fn worktree_remove(
        &self,
        environment: &str,
        path: &str,
    ) -> Result<(), CommandError> {
        self.env_action(environment, "worktree.remove", &[("path", path)])?;
        Ok(())
    }

    /// `route.remove`: the environment refuses the route of a workspace.
    pub(crate) fn route_remove(
        &self,
        environment: &str,
        address: &str,
    ) -> Result<(), CommandError> {
        self.env_action(environment, "route.remove", &[("address", address)])?;
        Ok(())
    }

    /// The contract probes every route at once: the one asked for is returned.
    pub(crate) fn route_probe(&self, environment: &str, host: &str) -> Result<Route, CommandError> {
        self.usable(environment)?;
        let args = Map::from_iter([("probe".to_string(), Value::from(true))]);
        let routes: Vec<Route> = ask(&self.fleet, environment, "route.list", args, Some("routes"))?;
        routes
            .into_iter()
            .find(|r| r.host.as_deref() == Some(host))
            .ok_or_else(|| CommandError::new("invalid_request", "no route has this address"))
    }

    /// `repo.check`: whether GitHub still accepts the deploy key of this clone, asked now.
    pub(crate) fn key_check(
        &self,
        environment: &str,
        project: &str,
    ) -> Result<KeyCheck, CommandError> {
        self.usable(environment)?;
        let args = Map::from_iter([("project".to_string(), Value::from(project))]);
        let repository: Repository = ask(&self.fleet, environment, "repo.check", args, None)?;
        let state = match repository.key.access.as_ref().and_then(|a| a.read) {
            Some(true) => KeyState::Active,
            Some(false) => KeyState::Revoked,
            // GitHub cannot be reached from the environment.
            None => KeyState::Unknown,
        };
        self.remember_key(environment, project, &state, repository.key.fingerprint)?;
        Ok(KeyCheck { state })
    }

    /// `repo.prepare`, for a clone that is there: the public half of its deploy key, to add on
    /// GitHub again. Nothing is generated while the environment still has the key.
    pub(crate) fn key_show(
        &self,
        environment: &str,
        project: &str,
    ) -> Result<PublicKey, CommandError> {
        self.usable(environment)?;
        let listed = projects(&self.environments()?);
        let repository = listed
            .iter()
            .filter(|p| p.id == project)
            .flat_map(|p| &p.clones)
            .find(|clone| clone.environment == environment)
            .and_then(|clone| on_github(&clone.repository.remote))
            .ok_or_else(|| {
                CommandError::new("invalid_request", "no clone from GitHub has this name")
            })?;
        let url = format!("git@github.com:{}.git", deploy::full_name(repository)?);
        let args = Map::from_iter([("url".to_string(), Value::from(url))]);
        let key: PreparedKey = ask(&self.fleet, environment, "repo.prepare", args, None)?;
        Ok(PublicKey {
            title: plain(&key.key_title),
            public_key: plain(&key.public_key),
        })
    }

    /// `repo.move` on every environment that has the project, all of them answering: its identifier
    /// is the same everywhere. `group`: `None` for no group.
    pub(crate) fn project_regroup(
        &self,
        project: &str,
        group: Option<&str>,
    ) -> Result<(), CommandError> {
        let refuse = |code: &str, message: &str, subject: Option<&str>| CommandError {
            subject: subject.map(String::from),
            ..CommandError::new(code, message)
        };
        // What was collected before may be old.
        self.changed();
        let found = projects(&self.environments()?)
            .into_iter()
            .find(|p| p.id == project && !p.clones.is_empty())
            .ok_or_else(|| refuse("invalid_request", "no environment has this project", None))?;
        if found.group.as_deref() == group {
            return Ok(());
        }
        for clone in &found.clones {
            self.usable(&clone.environment)?;
        }
        if !found.workspaces.is_empty() {
            return Err(refuse("repo_in_use", "the project has workspaces", None));
        }
        let name = project.rsplit('/').next().unwrap_or(project);
        // Not moved under an orchestrator, which names the project without its group.
        let managing = self
            .orchestrators()?
            .into_iter()
            .find(|o| o.projects.iter().any(|p| p == name));
        if let Some(managing) = managing {
            return Err(refuse(
                "project_managed",
                "an orchestrator manages the project",
                Some(&managing.environment),
            ));
        }
        let moved = group.map_or(name.to_string(), |group| format!("{group}/{name}"));
        let ask_move = |environment: &str, project: &str, group: Option<&str>| {
            let args = Map::from_iter([
                ("project".to_string(), Value::from(project)),
                ("group".to_string(), Value::from(group)),
            ]);
            self.fleet
                .call(environment, Program::Env, "repo.move", args)
        };
        let mut done: Vec<&str> = Vec::new();
        for clone in &found.clones {
            if let Err(why) = ask_move(&clone.environment, project, group) {
                // The same project under two names would be two projects: each one is asked to move
                // back, whatever the others answered.
                done.retain(|on| ask_move(on, &moved, found.group.as_deref()).is_err());
                self.changed();
                if done.is_empty() {
                    return Err(why.into());
                }
                let stuck = done.join(", ");
                return Err(refuse(
                    "half_moved",
                    &format!("moved on {stuck}, not on {}", clone.environment),
                    Some(&stuck),
                ));
            }
            done.push(&clone.environment);
        }
        self.changed();
        Ok(())
    }

    /// As `spillway env rm`: the client stops managing it, nothing is erased on the machine,
    /// which is not contacted.
    pub(crate) fn environment_remove(&self, name: &str) -> Result<(), CommandError> {
        if name == LOCAL {
            return Err(CommandError::new(
                "invalid_request",
                "this workstation cannot be removed",
            ));
        }
        let local_data = |why: String| CommandError::new("local_data", why);
        if Environment::listed(&self.config, name)
            .map_err(local_data)?
            .is_none()
        {
            return Err(CommandError::new(
                "unknown_environment",
                format!("no environment is named '{name}'"),
            ));
        }
        let mut left = Vec::new();
        environments::update(&self.config, |list| {
            list.retain(|e| !matches!(e, Entry::Named(n) if n.name == name));
            left = list
                .iter()
                .filter_map(|e| match e {
                    Entry::Named(n) => Some(n.name.clone()),
                    Entry::Destination(_) => None,
                })
                .collect();
            Ok(())
        })
        .map_err(local_data)?;
        let _ = std::fs::remove_file(environments::key_file(&self.config, name));
        client::forget(name);
        self.changed();
        // Nor its own thresholds: another machine may get this name.
        let mut kept = settings::load(&self.config)?;
        let owned = kept.environment_thresholds.remove(name).is_some();
        if kept.defaults.forget(name) || owned {
            settings::save(&self.config, &kept)?;
        }
        lock(&self.curves).forget(name);
        // Another machine may get this name: what was read of this one goes. At time 0 no
        // read mark is old enough to be purged.
        let left: Vec<&str> = left.iter().map(String::as_str).collect();
        let mut store = lock(&self.store);
        store.purge(&left, &[], 0)?;
        // What happened there stays in the journal.
        let at = now();
        let gone = Event {
            at: time(at).ok_or_else(CommandError::answer)?,
            environment: name.into(),
            fact: Fact::EnvironmentRemoved,
        };
        store.add_events(&[gone], at)?;
        Ok(())
    }

    /// A refused key waits for the operator until a check says otherwise. `unknown` changes
    /// nothing.
    fn remember_key(
        &self,
        environment: &str,
        project: &str,
        state: &KeyState,
        fingerprint: Option<String>,
    ) -> Result<(), CommandError> {
        {
            let store = lock(&self.store);
            let mut refused = revoked_keys(&store, environment)?;
            let changed = match (state, fingerprint) {
                (KeyState::Revoked, Some(key)) => {
                    refused.insert(project.to_string(), key.clone()) != Some(key)
                }
                (KeyState::Active, _) => refused.remove(project).is_some(),
                _ => false,
            };
            if !changed {
                return Ok(());
            }
            store.save_state(environment, Kind::RevokedKeys, now(), &refused)?;
        }
        self.changed();
        Ok(())
    }

    /// `environment.request-limit`: applied at once on a local environment; a remote one takes a
    /// request its root service applies, and refuses what is above its ceiling.
    pub(crate) fn environment_limit(
        &self,
        environment: &str,
        key: &str,
        value: u32,
    ) -> Result<Asked, CommandError> {
        let refused = |why: &str| CommandError::new("invalid_request", why);
        if !["max_workspaces", "max_runs"].contains(&key) || value == 0 {
            return Err(refused("a limit is a whole number of workspaces or runs"));
        }
        self.usable(environment)?;
        // The bound of the command line: a remote environment has its own ceiling.
        if key == "max_workspaces" && value > LOCAL_WORKSPACES_MAX {
            let none = Map::new();
            let info: EnvironmentInfo =
                ask(&self.fleet, environment, "environment.info", none, None)?;
            if info.kind == EnvironmentKind::Local {
                return Err(refused("the limit of this workstation goes from 1 to 16"));
            }
        }
        let args = Map::from_iter([(key.to_string(), Value::from(value))]);
        self.ask_of_root(environment, "environment.request-limit", args)
    }

    /// `environment.request-roles`: they replace those the environment has. It, then its root
    /// service, judge them.
    pub(crate) fn environment_roles(
        &self,
        environment: &str,
        roles: &[String],
    ) -> Result<Asked, CommandError> {
        let asked: Vec<&str> = roles.iter().map(String::as_str).collect();
        environments::check_roles(&asked).map_err(usage)?;
        let args = Map::from_iter([("roles".to_string(), Value::from(asked))]);
        self.ask_of_root(environment, "environment.request-roles", args)
    }

    /// `environment.request-runner`; `None`: runs stay on the environment.
    pub(crate) fn environment_runner(
        &self,
        environment: &str,
        runner: Option<&str>,
    ) -> Result<Asked, CommandError> {
        let args = Map::from_iter([("runner".to_string(), Value::from(runner))]);
        self.ask_of_root(environment, "environment.request-runner", args)
    }

    fn ask_of_root(
        &self,
        environment: &str,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Asked, CommandError> {
        let answer = self.env_request(environment, command, args)?;
        let pending = answer["request"]["state"] == "pending";
        Ok(Asked { pending })
    }

    /// `identity.status`: whether each part is set, never the addresses.
    pub(crate) fn identity_status(
        &self,
        environment: &str,
    ) -> Result<IdentityStatus, CommandError> {
        self.usable(environment)?;
        let none = Map::new();
        Ok(ask(
            &self.fleet,
            environment,
            "identity.status",
            none,
            None,
        )?)
    }

    /// `identity.setup`. The addresses go to the environment and nowhere else: what it answers
    /// in words is not trusted to leave them out.
    pub(crate) fn identity_setup(
        &self,
        environment: &str,
        github: &str,
        gitlab: &str,
    ) -> Result<IdentityStatus, CommandError> {
        self.usable(environment)?;
        let emails = json!({"github": github, "gitlab": gitlab});
        let args = Map::from_iter([("emails".to_string(), emails)]);
        let done = ask(&self.fleet, environment, "identity.setup", args, None);
        // Even a failure may have changed something.
        self.changed();
        done.map_err(|problem| without_addresses(CommandError::from(problem), [github, gitlab]))
    }

    pub(crate) fn latest_release(&self) -> Result<LatestRelease, CommandError> {
        let latest = self
            .fleet
            .latest_release()
            .map_err(|why| CommandError::new("unreachable", why))?;
        Ok(LatestRelease { latest })
    }

    /// `environment.request-update`, never to a version that is not newer than the one in place.
    /// The environment checks that again, and the signature and checksums of the release before
    /// it replaces anything. A local one applies it at once; a remote one leaves it to its
    /// root service.
    pub(crate) fn environment_update(
        &self,
        environment: &str,
        version: &str,
    ) -> Result<Asked, CommandError> {
        self.usable(environment)?;
        let current = self.fleet.version(environment, Program::Env)?.version;
        if !is_update(&current, version) {
            return Err(CommandError::new(
                "update_refused",
                "this is not a newer stable version than the one installed",
            ));
        }
        let args = Map::from_iter([("version".to_string(), Value::from(version))]);
        self.ask_of_root(environment, "environment.request-update", args)
    }

    pub(crate) fn check_environment(&self, environment: &str) -> Result<(), CommandError> {
        self.usable(environment)?;
        let checks: Vec<Check> = ask(
            &self.fleet,
            environment,
            "environment.check",
            Map::new(),
            Some("checks"),
        )?;
        lock(&self.store).save_state(environment, Kind::Checks, now(), &checks)?;
        self.changed();
        Ok(())
    }

    pub(crate) fn task_command(
        &self,
        orchestrator: &str,
        command: &str,
        args: Value,
    ) -> Result<Value, CommandError> {
        let Value::Object(args) = args else {
            return Err(CommandError::answer());
        };
        Ok(self
            .fleet
            .call(orchestrator, Program::Orchestrator, command, args)?)
    }

    fn task_action(
        &self,
        orchestrator: &str,
        command: &str,
        args: Value,
    ) -> Result<(), CommandError> {
        let done = self.task_command(orchestrator, command, args);
        self.changed();
        done?;
        Ok(())
    }

    pub(crate) fn task_stop(&self, orchestrator: &str, task: &str) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        self.task_action(orchestrator, "task.stop", json!({ "task": task }))
    }

    pub(crate) fn task_retry(&self, orchestrator: &str, task: &str) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        self.task_action(orchestrator, "task.retry", json!({ "task": task }))
    }

    /// An approval is only ever asked for the highest level: that is the one approved, also for
    /// a task of a lower level that failures moved up. Without a matrix on this workstation, the
    /// level of the task.
    ///
    /// On a remote orchestrator only the operator account approves, for the `repository` the
    /// operator was shown: that account cannot read the tasks, so it is told which one.
    pub(crate) fn task_approve(
        &self,
        orchestrator: &str,
        task: &str,
        repository: Option<String>,
        passphrase: Option<String>,
    ) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let operator = if self.is_remote(orchestrator)? {
            let repository = repository.ok_or_else(|| {
                CommandError::new("invalid_request", "the repository of the task is needed")
            })?;
            Some((repository, self.operator_key(passphrase)?))
        } else {
            None
        };
        let shown = self.task_command(orchestrator, "task.show", json!({ "task": task }))?;
        let level = shown
            .get("task")
            .and_then(|t| t.get("level"))
            .and_then(Value::as_u64)
            .ok_or_else(CommandError::answer)?;
        let waits = shown["task"]["waiting_reason"] == "approval";
        let level = match self.load_matrix() {
            Ok(matrix) if waits => u64::from(matrix.top_level()),
            _ => level,
        };
        let mut args = json!({ "task": task, "level": level, "by": "operator" });
        let Some((repository, (key, unlock))) = operator else {
            return self.task_action(orchestrator, "task.approve", args);
        };
        args["repo"] = json!(repository);
        let Value::Object(args) = args else {
            return Err(CommandError::answer());
        };
        let program = Program::Orchestrator;
        let done =
            self.fleet
                .operator_call(orchestrator, &key, &unlock, program, "task.approve", args);
        self.changed();
        done?;
        Ok(())
    }

    pub(crate) fn task_lower_level(
        &self,
        orchestrator: &str,
        task: &str,
        level: u32,
    ) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let args = json!({ "task": task, "level": level });
        self.task_action(orchestrator, "task.lower-level", args)
    }

    /// Answers with the identifier of the new task.
    pub(crate) fn task_create(&self, task: NewTask) -> Result<String, CommandError> {
        self.usable_orchestrator(&task.orchestrator)?;
        let args = serde_json::to_value(&task).map_err(|_| CommandError::answer())?;
        let done = self.task_command(&task.orchestrator, "task.create", args);
        self.changed();
        let id = done?
            .get("task")
            .and_then(|t| t.get("id")?.as_str().map(String::from));
        id.ok_or_else(CommandError::answer)
    }

    /// `stop_tasks`: the operator agreed to stop what is at work.
    pub(crate) fn project_stop(
        &self,
        orchestrator: &str,
        project: &str,
        stop_tasks: bool,
    ) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let args = json!({ "project": project, "stop_tasks": stop_tasks });
        self.task_action(orchestrator, "project.stop", args)
    }

    pub(crate) fn project_start(
        &self,
        orchestrator: &str,
        project: &str,
    ) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let args = json!({ "project": project });
        self.task_action(orchestrator, "project.start", args)
    }

    /// As `spillway task move` does it.
    pub(crate) fn project_move(
        &self,
        project: &str,
        from: &str,
        to: &str,
    ) -> Result<(), CommandError> {
        if from == to {
            return Err(CommandError::new(
                "invalid_request",
                "it is the same orchestrator",
            ));
        }
        self.usable_orchestrator(from)?;
        self.usable_orchestrator(to)?;
        let call = |on: &str, command: &str, args| self.task_command(on, command, args);
        let done = moving::project(call, from, to, project);
        self.changed();
        done.map(drop).map_err(|stopped| match stopped {
            Stopped::NotManaged => CommandError::new(
                "project_not_assigned",
                "the old orchestrator does not manage this project",
            ),
            Stopped::AlreadyManaged => CommandError::new(
                "project_already_assigned",
                "the new orchestrator already manages this project",
            ),
            Stopped::Local => CommandError::new(
                "invalid_state",
                "the tasks of this project run on 'local', which is another machine for the new \
                 orchestrator",
            ),
            Stopped::Before(error) => error,
            Stopped::Undone { error, back } => {
                let then = if back {
                    "the project stays where it was"
                } else {
                    "and the old orchestrator must be given the project again (project.assign)"
                };
                let message = format!("{}: the move failed, {then}", error.message);
                CommandError::new(&error.code, message)
            }
            Stopped::Unreleased(error) => {
                let message = format!(
                    "{project} now runs on {to}, but the old orchestrator kept it exported: {}",
                    error.message
                );
                CommandError::new(&error.code, message)
            }
        })
    }

    /// What is not given is kept.
    pub(crate) fn save_configuration(&self, change: Save) -> Result<Configuration, CommandError> {
        let mut kept = settings::load(&self.config)?;
        if let Some(enabled) = change.shortcuts_enabled {
            kept.shortcuts_enabled = enabled;
        }
        if let Some(thresholds) = change.thresholds {
            kept.thresholds = thresholds;
        }
        if let Some(own) = change.environment_thresholds {
            kept.environment_thresholds = own;
        }
        if let Some(shortcuts) = change.shortcuts {
            kept.shortcuts = shortcuts;
        }
        if let Some(welcome) = change.welcome {
            kept.welcome = welcome;
        }
        if let Some(defaults) = change.defaults {
            kept.defaults = defaults;
        }
        if let Some(notifications) = change.notifications {
            kept.notifications = notifications;
        }
        if let Some(ssh_agent) = change.ssh_agent {
            kept.approvals.ssh_agent = ssh_agent;
        }
        settings::check(&kept).map_err(|why| CommandError::new("invalid_request", why))?;
        settings::save(&self.config, &kept)?;
        self.configuration()
    }

    pub(crate) fn mark_read(&self, ids: &[String], read: bool) -> Result<(), CommandError> {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut store = lock(&self.store);
        if read {
            store.mark_read(&ids, now())?;
        } else {
            store.mark_unread(&ids)?;
        }
        Ok(())
    }
}

/// A refusal of `identity.setup` as the view may have it: neither text holds an address.
fn without_addresses(mut error: CommandError, mut addresses: [&str; 2]) -> CommandError {
    // The longer first: one address may be the end of the other.
    addresses.sort_by_key(|a| std::cmp::Reverse(a.len()));
    for address in addresses.into_iter().filter(|a| !a.is_empty()) {
        error.message = error.message.replace(address, "…");
        if let Some(subject) = &mut error.subject {
            *subject = subject.replace(address, "…");
        }
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_the_message_nor_the_subject_keeps_an_address() {
        let mut error =
            CommandError::new("failed", "cannot write b.a@example.com or a@example.com");
        error.subject = Some("b.a@example.com a@example.com".into());
        let found = without_addresses(error, ["a@example.com", "b.a@example.com"]);
        assert_eq!(found.message, "cannot write … or …");
        assert_eq!(found.subject.as_deref(), Some("… …"));
    }
}
