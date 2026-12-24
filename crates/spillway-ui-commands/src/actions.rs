//! The actions. Each one passes the gate of [`App::usable`] first: nothing is sent to an
//! environment that does not answer now, whatever the view shows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway::moving::{self, Stopped};
use spillway::transport::Program;
use spillway_common::environment::Check;
use spillway_ui_data::{Kind, Thresholds};

use crate::app::{lock, now, App};
use crate::reads::Configuration;
use crate::snapshots::ask;
use crate::{settings, CommandError, Fleet};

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
}

impl<F: Fleet> App<F> {
    /// `workspace.down`, never with `force`.
    pub(crate) fn workspace_down(&self, environment: &str, slug: &str) -> Result<(), CommandError> {
        self.usable(environment)?;
        let args = Map::from_iter([("slug".to_string(), Value::from(slug))]);
        let done = self
            .fleet
            .call(environment, Program::Env, "workspace.down", args);
        // Even a failure may have changed something.
        self.changed();
        done?;
        Ok(())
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

    fn task_command(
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

    /// The level approved is the one the task has now.
    pub(crate) fn task_approve(&self, orchestrator: &str, task: &str) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let shown = self.task_command(orchestrator, "task.show", json!({ "task": task }))?;
        let level = shown
            .get("task")
            .and_then(|t| t.get("level"))
            .and_then(Value::as_u64)
            .ok_or_else(CommandError::answer)?;
        let args = json!({ "task": task, "level": level, "by": "operator" });
        self.task_action(orchestrator, "task.approve", args)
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
    pub(crate) fn save_configuration(
        &self,
        shortcuts_enabled: Option<bool>,
        thresholds: Option<Thresholds>,
        shortcuts: Option<BTreeMap<String, String>>,
    ) -> Result<Configuration, CommandError> {
        let mut kept = settings::load(&self.config)?;
        if let Some(enabled) = shortcuts_enabled {
            kept.shortcuts_enabled = enabled;
        }
        if let Some(thresholds) = thresholds {
            kept.thresholds = thresholds;
        }
        if let Some(shortcuts) = shortcuts {
            kept.shortcuts = shortcuts;
        }
        settings::check(&kept).map_err(|why| CommandError::new("invalid_request", why))?;
        settings::save(&self.config, &kept)?;
        self.configuration()
    }

    pub(crate) fn mark_read(&self, ids: &[String]) -> Result<(), CommandError> {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        lock(&self.store).mark_read(&ids, now())?;
        Ok(())
    }
}
