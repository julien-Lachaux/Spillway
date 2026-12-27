//! The reaction rules of the projects, and the agents their definitions turn on.

use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway::client;
use spillway::transport::Program;
use spillway_orchestrator::rules::{Listed, ShownPass};
use spillway_project::catalog::{self, Item, Kind};
use spillway_ui_data::Status;

use crate::app::App;
use crate::reads::{argument, hosts, Collected};
use crate::snapshots::ask;
use crate::{CommandError, Fleet};

#[derive(Debug, Clone, Serialize)]
pub(crate) struct OfProject {
    orchestrator: String,
    #[serde(flatten)]
    listed: Listed,
}

/// How the agent sessions of a project are isolated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Standard,
    Sandbox,
    Container,
    /// Not a mode this version knows: never taken for the standard one.
    Unknown,
}

impl Mode {
    fn of(definition: &Value) -> Self {
        Self::read(&definition["agents"]["isolation"])
    }

    fn read(isolation: &Value) -> Self {
        match (isolation, isolation.as_str()) {
            (Value::Null, _) => Self::Standard,
            (_, Some("standard")) => Self::Standard,
            (_, Some("sandbox")) => Self::Sandbox,
            (_, Some("container")) => Self::Container,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Agents {
    base: Option<String>,
    /// Whether the project has a definition. Without one, nothing is turned off.
    defined: bool,
    mode: Mode,
    agents: Vec<Item>,
}

/// The answer of `project.definition` and the definition in it, `null` without one.
fn definition_of(
    fleet: &impl Fleet,
    environment: &str,
    project: &str,
) -> Result<(Value, Value), CommandError> {
    let args = argument("project", project);
    let answer: Value = ask(fleet, environment, "project.definition", args, None)?;
    let definition = match answer.get("definition").and_then(Value::as_str) {
        None => Value::Null,
        Some(text) => {
            let table: toml::Table = text.parse().map_err(|_| {
                CommandError::new("definition_invalid", "the definition is not valid TOML")
            })?;
            serde_json::to_value(table).map_err(|_| CommandError::answer())?
        }
    };
    Ok((answer, definition))
}

/// `None`: the environment did not say, or the definition cannot be read.
pub(crate) fn mode_of(fleet: &impl Fleet, environment: &str, project: &str) -> Option<Mode> {
    let (_, definition) = definition_of(fleet, environment, project).ok()?;
    Some(Mode::of(&definition))
}

impl<F: Fleet> App<F> {
    /// `rule.list` of every orchestrator. One that does not answer, or is too old to know the
    /// command, is named.
    pub(crate) fn rules(&self) -> Result<Collected<OfProject>, CommandError> {
        let environments = self.environments()?;
        let mut all = Collected {
            items: Vec::new(),
            missing: Vec::new(),
        };
        for (name, snapshot) in hosts(&environments) {
            let listed = (snapshot.status == Status::Ok)
                .then(|| {
                    self.fleet.version(name, Program::Orchestrator).ok()?;
                    let mut data = self
                        .fleet
                        .call(name, Program::Orchestrator, "rule.list", Map::new())
                        .ok()?;
                    let projects = data.get_mut("projects").map(Value::take)?;
                    serde_json::from_value::<Vec<Listed>>(projects).ok()
                })
                .flatten();
            match listed {
                Some(listed) => all.items.extend(listed.into_iter().map(|listed| OfProject {
                    orchestrator: name.into(),
                    listed,
                })),
                None => all.missing.push(name.into()),
            }
        }
        Ok(all)
    }

    /// The passes of one rule, the last first.
    pub(crate) fn rule_runs(
        &self,
        orchestrator: &str,
        project: &str,
        rule: &str,
    ) -> Result<Vec<ShownPass>, CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let args = json!({ "project": project, "rule": rule });
        let mut data = self.task_command(orchestrator, "rule.runs", args)?;
        let runs = data.get_mut("runs").map(Value::take).unwrap_or_default();
        Ok(client::typed(runs)?)
    }

    pub(crate) fn rule_enable(
        &self,
        orchestrator: &str,
        project: &str,
        rule: &str,
        environment: &str,
        enabled: bool,
        passphrase: Option<String>,
    ) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let args = json!({
            "project": project, "rule": rule, "environment": environment, "enabled": enabled,
        });
        // Turning a rule off is always possible, without the key.
        if enabled && self.is_remote(orchestrator)? {
            let Value::Object(args) = args else {
                return Err(CommandError::answer());
            };
            let (key, unlock) = self.operator_key(passphrase)?;
            let program = Program::Orchestrator;
            self.fleet
                .operator_call(orchestrator, &key, &unlock, program, "rule.enable", args)?;
            return Ok(());
        }
        self.task_command(orchestrator, "rule.enable", args)?;
        Ok(())
    }

    /// The agents of the catalogue for the definition at the base branch of a clone.
    pub(crate) fn project_agents(
        &self,
        environment: &str,
        project: &str,
    ) -> Result<Agents, CommandError> {
        self.usable(environment)?;
        let (answer, definition) = definition_of(&self.fleet, environment, project)?;
        let defined = !definition.is_null();
        let mut agents = catalog::deduce(&definition);
        agents.retain(|item| item.kind == Kind::Agent);
        if !defined {
            for agent in &mut agents {
                agent.active = true;
                agent.reason = "no definition";
            }
        }
        Ok(Agents {
            base: answer.get("base").and_then(Value::as_str).map(Into::into),
            defined,
            mode: Mode::of(&definition),
            agents,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_mode_that_is_not_known_is_never_the_standard_one() {
        for (isolation, mode) in [
            (Value::Null, Mode::Standard),
            (json!("standard"), Mode::Standard),
            // Its former name is refused by the definition.
            (json!("shared"), Mode::Unknown),
            (json!("sandbox"), Mode::Sandbox),
            (json!("container"), Mode::Container),
            (json!("vm"), Mode::Unknown),
            (json!(1), Mode::Unknown),
        ] {
            assert_eq!(Mode::read(&isolation), mode, "{isolation}");
        }
    }
}
