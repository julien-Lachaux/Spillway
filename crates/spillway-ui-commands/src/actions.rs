//! The actions. Each one passes the gate of [`App::usable`] first: nothing is sent to an
//! environment that does not answer now, whatever the view shows.

use serde_json::{json, Map, Value};
use spillway::transport::Program;
use spillway_common::environment::Check;
use spillway_ui_data::Kind;

use crate::app::{lock, now, App};
use crate::reads::Configuration;
use crate::snapshots::ask;
use crate::{settings, CommandError, Fleet};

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

    pub(crate) fn save_configuration(
        &self,
        shortcuts_enabled: bool,
    ) -> Result<Configuration, CommandError> {
        let mut kept = settings::load(&self.config)?;
        kept.shortcuts_enabled = shortcuts_enabled;
        settings::save(&self.config, &kept)?;
        self.configuration()
    }

    pub(crate) fn mark_read(&self, ids: &[String]) -> Result<(), CommandError> {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        lock(&self.store).mark_read(&ids, now())?;
        Ok(())
    }
}
