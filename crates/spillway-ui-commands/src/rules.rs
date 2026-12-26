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

#[derive(Debug, Serialize)]
pub(crate) struct Agents {
    base: Option<String>,
    /// Whether the project has a definition. Without one, nothing is turned off.
    defined: bool,
    agents: Vec<Item>,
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
        let args = argument("project", project);
        let answer: Value = ask(&self.fleet, environment, "project.definition", args, None)?;
        let text = answer.get("definition").and_then(Value::as_str);
        let definition = match text {
            None => Value::Null,
            Some(text) => {
                let table: toml::Table = text.parse().map_err(|_| {
                    CommandError::new("definition_invalid", "the definition is not valid TOML")
                })?;
                serde_json::to_value(table).map_err(|_| CommandError::answer())?
            }
        };
        let mut agents = catalog::deduce(&definition);
        agents.retain(|item| item.kind == Kind::Agent);
        if text.is_none() {
            for agent in &mut agents {
                agent.active = true;
                agent.reason = "no definition";
            }
        }
        Ok(Agents {
            base: answer.get("base").and_then(Value::as_str).map(Into::into),
            defined: text.is_some(),
            agents,
        })
    }
}
