//! The providers of agents of one environment (`providers.toml`): read, previewed, changed and
//! removed. The environment judges every value; on a remote one the file is root's, and only the
//! text to add is given. No key is ever read back.

use std::collections::BTreeMap;
use std::thread;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway::transport::Program;
use spillway_common::environment::Role;
use spillway_routing::plain;
use spillway_ui_data::{Snapshot, Status};

use crate::app::App;
use crate::reads::{argument, list};
use crate::snapshots::ask;
use crate::{CommandError, Fleet};

/// An entry of `provider.check`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ProviderState {
    provider: String,
    #[serde(default)]
    environment: String,
    configured: bool,
    /// `null`: not tested.
    responds: Option<bool>,
    /// What the operator wrote of it; absent from an older environment.
    #[serde(default)]
    quota: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ProviderSettings {
    file: String,
    /// The operator's own file; otherwise root changes it.
    editable: bool,
    /// Whom the agents run as there: a key must be readable by it.
    account: Option<String>,
    egress_file: String,
    egress_problem: Option<String>,
    domains: Vec<String>,
    keys_folder: String,
    providers: Vec<Described>,
    /// Of the programs asked for, those that are there: installed, declared or not.
    found: Vec<Found>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Found {
    name: String,
    path: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Described {
    provider: String,
    command: Vec<String>,
    test: Option<Vec<String>>,
    models: BTreeMap<String, String>,
    quota: Option<String>,
    note: Option<String>,
    container: Option<DescribedContainer>,
}

#[derive(Debug, Serialize, Deserialize)]
struct DescribedContainer {
    program: String,
    program_found: bool,
    command: Vec<String>,
    key: Option<String>,
    key_file: Option<String>,
    /// `null`: it needs none.
    key_readable: Option<bool>,
}

/// What `provider.set` is given; the environment checks it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wanted {
    provider: String,
    command: Vec<String>,
    test: Option<Vec<String>>,
    models: BTreeMap<String, String>,
    quota: Option<String>,
    note: Option<String>,
    container: Option<WantedContainer>,
    domains: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WantedContainer {
    program: String,
    command: Vec<String>,
    key: Option<String>,
    key_file: Option<String>,
}

/// What is written, or would be.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Change {
    written: bool,
    file: String,
    section: String,
    egress_file: String,
    domains_added: Vec<String>,
    /// The whole new text of `egress_file`; `null`: it does not change.
    egress: Option<String>,
}

fn clean(text: &mut String) {
    *text = plain(text);
}

fn clean_all<'a>(texts: impl IntoIterator<Item = &'a mut String>) {
    texts.into_iter().for_each(clean);
}

fn lines(text: &str) -> String {
    text.lines().map(|l| plain(l) + "\n").collect()
}

impl ProviderSettings {
    fn clean(mut self) -> Self {
        clean_all([&mut self.file, &mut self.egress_file, &mut self.keys_folder]);
        clean_all(self.account.iter_mut().chain(&mut self.egress_problem));
        clean_all(&mut self.domains);
        for one in &mut self.found {
            clean_all([&mut one.name, &mut one.path]);
        }
        for one in &mut self.providers {
            clean(&mut one.provider);
            clean_all(one.command.iter_mut().chain(one.test.iter_mut().flatten()));
            clean_all(one.quota.iter_mut().chain(&mut one.note));
            one.models = std::mem::take(&mut one.models)
                .iter()
                .map(|(id, name)| (plain(id), plain(name)))
                .collect();
            if let Some(container) = &mut one.container {
                clean(&mut container.program);
                clean_all(&mut container.command);
                clean_all(container.key.iter_mut().chain(&mut container.key_file));
            }
        }
        self
    }
}

impl<F: Fleet> App<F> {
    /// The providers of every environment where agents work, asked at the same time, and the
    /// environments that did not give theirs. `test`: their test commands run first, or one's.
    pub(crate) fn providers(
        &self,
        environments: &[Snapshot],
        test: Option<Option<&str>>,
    ) -> (Vec<ProviderState>, Vec<String>) {
        let mut args = Map::new();
        if let Some(only) = test {
            args.insert("test".into(), Value::Bool(true));
            if let Some(only) = only {
                args.insert("provider".into(), only.into());
            }
        }
        let names: Vec<&str> = environments
            .iter()
            .filter(|s| s.status == Status::Ok && s.has_role(Role::Dev))
            .filter_map(|s| s.name.as_deref())
            .collect();
        let of = |name: &str| {
            let command = "provider.check";
            let data = self.fleet.call(name, Program::Env, command, args.clone());
            list(data.ok()?, "providers")
        };
        let answers: Vec<_> = thread::scope(|scope| {
            let asked: Vec<_> = names.iter().map(|n| scope.spawn(|| of(n))).collect();
            let answers = asked.into_iter().map(|a| a.join().unwrap_or_default());
            answers.collect()
        });
        let (mut providers, mut unanswered) = (Vec::new(), Vec::new());
        for (name, answer) in names.into_iter().zip(answers) {
            let Some(answer) = answer else {
                unanswered.push(name.to_string());
                continue;
            };
            for one in answer {
                let Ok(mut one) = serde_json::from_value::<ProviderState>(one) else {
                    continue;
                };
                clean(&mut one.provider);
                clean_all(one.quota.iter_mut().chain(&mut one.note));
                one.environment = name.into();
                providers.push(one);
            }
        }
        (providers, unanswered)
    }

    pub(crate) fn provider_settings(
        &self,
        environment: &str,
        look_for: &[String],
    ) -> Result<ProviderSettings, CommandError> {
        self.usable(environment)?;
        let args = Map::from_iter([("look_for".to_string(), json!(look_for))]);
        let shown: ProviderSettings = ask(&self.fleet, environment, "provider.show", args, None)?;
        Ok(shown.clean())
    }

    /// `write`: false only says what would be written.
    pub(crate) fn provider_save(
        &self,
        environment: &str,
        wanted: &Wanted,
        write: bool,
    ) -> Result<Change, CommandError> {
        self.usable(environment)?;
        let Ok(Value::Object(mut args)) = serde_json::to_value(wanted) else {
            return Err(CommandError::answer());
        };
        args.insert("dry_run".into(), json!(!write));
        let mut change: Change = ask(&self.fleet, environment, "provider.set", args, None)?;
        if change.written != write {
            return Err(CommandError::answer());
        }
        clean_all([&mut change.file, &mut change.egress_file]);
        clean_all(&mut change.domains_added);
        change.section = lines(&change.section);
        change.egress = change.egress.as_deref().map(lines);
        Ok(change)
    }

    /// The key goes to the environment on the standard input of its command, and nowhere else.
    pub(crate) fn provider_key(
        &self,
        environment: &str,
        provider: &str,
        key: String,
    ) -> Result<(), CommandError> {
        // Its file is root's there: the key must not even be sent.
        if self.is_remote(environment)? {
            return Err(CommandError::new(
                "not_permitted",
                "on a remote environment, root writes the key",
            ));
        }
        self.usable(environment)?;
        let mut args = argument("provider", provider);
        args.insert("key".into(), key.into());
        self.fleet
            .call(environment, Program::Env, "provider.set-key", args)?;
        Ok(())
    }

    pub(crate) fn provider_remove(
        &self,
        environment: &str,
        provider: &str,
    ) -> Result<(), CommandError> {
        self.usable(environment)?;
        let args = argument("provider", provider);
        self.fleet
            .call(environment, Program::Env, "provider.remove", args)?;
        Ok(())
    }
}
