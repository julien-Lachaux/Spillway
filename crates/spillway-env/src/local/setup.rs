//! `spillway-env setup`. On a workstation: the settings file, the proxy and the metrics
//! collector, as user units; nothing there needs root, and nothing made by someone else is
//! replaced. On a remote environment, run by root: the missing roles and runner settings of the
//! file root has made, and nothing else.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{Kind, Role};
use spillway_common::operator::OPERATOR_DIR;
use spillway_engine::{ImageRef, Labels, NetworkName, NetworkSpec, ObjectKind, PullPolicy};

use super::proxy;
use crate::command::{row, Answer};
use crate::engine::{self, ProxyUnit};
use crate::machine::{read_bounded, Machine};
use crate::repo::layout;
use crate::settings::{self, Settings, Source};
use crate::workspaces::store::{create_private_dir, write_atomically};
use crate::workspaces::{approval, route};
use crate::{linux, requests, update, workspaces};

const DEFAULT_NAME: &str = "local";
/// Time the proxy has to answer once its unit is started.
const PROXY_WAIT: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_millis(500);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    name: Option<String>,
    operator: Option<String>,
    port: Option<String>,
    image: Option<String>,
    runner: Option<String>,
    agent_user: Option<String>,
}

/// The account the agents run under on a remote environment.
pub const DEFAULT_AGENT_USER: &str = "spillway-agent";

impl Options {
    /// The arguments kept in the call journal: not the operator's name, nor an image reference.
    pub fn recorded(&self) -> Map<String, Value> {
        [
            ("name", &self.name),
            ("port", &self.port),
            ("runner", &self.runner),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key.into(), value.clone()?.into())))
        .collect()
    }

    /// What follows `setup`. The error is a usage message.
    pub fn parse(rest: &[&str]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut words = rest.iter();
        while let Some(word) = words.next() {
            let slot = match *word {
                "--name" => &mut options.name,
                "--operator" => &mut options.operator,
                "--port" => &mut options.port,
                "--image" => &mut options.image,
                "--runner" => &mut options.runner,
                "--agent-user" => &mut options.agent_user,
                other => return Err(format!("unexpected argument {other:?}")),
            };
            let value = words
                .next()
                .ok_or_else(|| format!("{word} needs a value"))?;
            if slot.replace((*value).to_string()).is_some() {
                return Err(format!("{word} is given twice"));
            }
        }
        for (option, key, value) in [
            ("--name", settings::ENV_NAME, &options.name),
            ("--operator", settings::OPERATOR, &options.operator),
            ("--port", settings::PROXY_PORT, &options.port),
            ("--runner", settings::RUNNER, &options.runner),
        ] {
            if value.as_ref().is_some_and(|v| !settings::is_valid(key, v)) {
                return Err(format!("{option}: invalid value"));
            }
        }
        Ok(options)
    }
}

fn refused(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::NotPermitted, message)
}

fn runtime(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

/// Whether the file is there. One without our first line is refused: it is not ours to replace.
fn ours(file: &Path) -> Result<bool, ContractError> {
    match read_bounded(file, 64 * 1024) {
        Ok(bytes) if bytes.starts_with(proxy::MARKER.as_bytes()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(refused(format!(
            "{} was not written by spillway-env setup: move it away first",
            file.display()
        ))),
    }
}

fn invalid_setting(key: &str) -> ContractError {
    ContractError::new(
        ErrorCode::NotConfigured,
        format!("invalid {key} in the settings file: correct it first"),
    )
}

/// The roles and the runner to add. An existing value is never replaced.
fn role_values(
    current: &Settings,
    runner: Option<&str>,
) -> Result<Vec<(&'static str, String)>, ContractError> {
    let mut values = Vec::new();
    if current.is_invalid(settings::ROLES) {
        return Err(invalid_setting(settings::ROLES));
    }
    if current.get(settings::ROLES).is_none() {
        let roles = match current.kind {
            Kind::Remote => Role::Dev.as_str().to_string(),
            // The workstation holds the interface, and carries projects.
            Kind::Local => format!("{},{}", Role::Sensei.as_str(), Role::Dev.as_str()),
        };
        values.push((settings::ROLES, roles));
    }
    if let Some(runner) = runner {
        if current.is_invalid(settings::RUNNER) {
            return Err(invalid_setting(settings::RUNNER));
        }
        match current.get(settings::RUNNER) {
            None => values.push((settings::RUNNER, runner.to_string())),
            Some(kept) if kept != runner => crate::log(&format!(
                "warning: {} is already set: it is kept",
                settings::RUNNER
            )),
            Some(_) => {}
        }
    }
    Ok(values)
}

/// The settings to write on a local environment: what is asked, and what it needs and does not
/// have.
fn values(
    current: &Settings,
    options: &Options,
) -> Result<Vec<(&'static str, String)>, ContractError> {
    let mut values = Vec::new();
    for (key, asked, default) in [
        (settings::ENV_NAME, &options.name, Some(DEFAULT_NAME)),
        (settings::OPERATOR, &options.operator, None),
        (settings::PROXY_PORT, &options.port, None),
    ] {
        if let Some(value) = asked {
            values.push((key, value.clone()));
        } else if current.is_invalid(key) {
            return Err(invalid_setting(key));
        } else if let (None, Some(default)) = (current.get(key), default) {
            values.push((key, default.to_string()));
        }
    }
    values.extend(role_values(current, options.runner.as_deref())?);
    Ok(values)
}

/// A remote environment: the file belongs to root, and every account reads it.
async fn remote(
    machine: &Machine,
    current: &Settings,
    options: &Options,
) -> Result<Answer, ContractError> {
    if !machine.is_root() {
        return Err(refused(
            "this is a remote environment: run setup as root to set it up",
        ));
    }
    let local_only = [
        &options.name,
        &options.operator,
        &options.port,
        &options.image,
    ];
    if local_only.iter().any(|o| o.is_some()) {
        return Err(ContractError::invalid(
            "only --runner and --agent-user apply to a remote environment",
        ));
    }
    let file = match &current.source {
        Source::Read(file) => file,
        Source::Unreadable(file, why) => {
            return Err(ContractError::new(
                ErrorCode::NotConfigured,
                format!("cannot read {}: {why}", file.display()),
            ))
        }
        Source::Missing => return Err(super::internal("a remote environment without a file")),
    };
    let values = role_values(current, options.runner.as_deref())?;
    if !values.is_empty() {
        super::write_remote_settings(file, &values)?;
    }
    let agent_user = options.agent_user.as_deref();
    let agent_user = agent_user.unwrap_or(DEFAULT_AGENT_USER);
    let service = install_service(machine, agent_user).await?;
    let settings = Settings::load(machine);
    let approvals = operator_folder(machine, &settings, agent_user)?;
    let roles = settings.get(settings::ROLES).unwrap_or_default();
    let runner = settings.get(settings::RUNNER);
    let file = file.display().to_string();
    Ok(Answer::Other {
        json: json!({
            "settings": file, "roles": roles, "runner": runner, "service": service,
            "approvals": approvals,
        }),
        text: [
            row("SETTINGS", &file),
            row("ROLES", roles),
            row("RUNNER", runner.unwrap_or("(none)")),
            row("SERVICE", service.unwrap_or("(not installed)")),
            row(
                "APPROVALS",
                approvals.as_deref().unwrap_or("(no operator account)"),
            ),
        ]
        .concat(),
    })
}

/// The folder of the operator account, that the agents' account only reads: what the operator
/// approves is there. Without that account, nothing can be approved.
fn operator_folder(
    machine: &Machine,
    settings: &Settings,
    agent_user: &str,
) -> Result<Option<String>, ContractError> {
    let name = approval::operator_user(settings);
    let Some(account) = machine.account(name) else {
        crate::log(&format!(
            "warning: there is no operator account ({name}): no project command can be approved, and \
             no repository trusted from the application. \
             Create it, then run setup again"
        ));
        return Ok(None);
    };
    if machine.account(agent_user).map(|a| a.uid) == Some(account.uid) {
        return Err(refused(format!(
            "{name} is both the operator account and the agents': an agent could approve"
        )));
    }
    let folder = machine.path(OPERATOR_DIR);
    let failed =
        |e: std::io::Error| runtime(format!("cannot create the folder of the operator: {e}"));
    update::create_dir(&machine.path(update::SERVICE_DIR), 0o755).map_err(failed)?;
    update::create_dir(&folder, 0o755).map_err(failed)?;
    #[cfg(unix)]
    std::os::unix::fs::chown(&folder, Some(account.uid), Some(account.gid)).map_err(failed)?;
    #[cfg(not(unix))]
    let _ = account;
    Ok(Some(folder.display().to_string()))
}

/// The folders and units of `spillway-env-update`. It runs the binary that root installed: without
/// it, or without the agent account, there is nothing to install.
async fn install_service(
    machine: &Machine,
    agent_user: &str,
) -> Result<Option<&'static str>, ContractError> {
    let binary = machine.path(update::BIN_DIR).join("spillway-env");
    let account = machine.account(agent_user);
    let (true, Some(account)) = (binary.is_file(), account) else {
        crate::log(&format!(
            "warning: the update service is not installed: it needs {} and the account \
             {agent_user}",
            binary.display()
        ));
        return Ok(None);
    };
    let failed = |e: std::io::Error| runtime(format!("cannot create the service folders: {e}"));
    update::create_dir(&machine.path(update::SERVICE_DIR), 0o755).map_err(failed)?;
    update::create_dir(&machine.path(requests::STATUS_DIR), 0o755).map_err(failed)?;
    let folder = machine.path(requests::REQUESTS_DIR);
    update::create_dir(&folder, 0o700).map_err(failed)?;
    #[cfg(unix)]
    std::os::unix::fs::chown(&folder, Some(account.uid), Some(account.gid)).map_err(failed)?;
    #[cfg(not(unix))]
    let _ = account;
    linux::install_update_service(machine, agent_user)
        .await
        .map_err(runtime)?;
    Ok(Some(linux::UPDATE_UNIT))
}

pub async fn run(machine: &Machine, options: &Options) -> Result<Answer, ContractError> {
    let current = Settings::load(machine);
    if current.kind == Kind::Remote {
        return remote(machine, &current, options).await;
    }
    if options.agent_user.is_some() {
        return Err(ContractError::invalid(
            "--agent-user applies to a remote environment only",
        ));
    }
    if machine.is_root() {
        return Err(refused(
            "spillway-env does not run as root on a local environment: use your account",
        ));
    }
    if let Source::Unreadable(file, why) = &current.source {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            format!("cannot read {}: {why}", file.display()),
        ));
    }
    layout::check_layout(machine, &current)?;
    let in_home = |relative: &str| {
        machine
            .in_home(relative)
            .ok_or_else(|| super::internal("the home folder of the account is not known"))
    };
    let unit_file = in_home(&engine::proxy_unit_path(proxy::UNIT))?;
    let config = in_home(proxy::CONFIG_FILE)?;
    let routes = in_home(workspaces::ROUTES_DIR)?;
    let hand_made = in_home(".config/systemd/user")?.join(proxy::SERVICE);
    let installed = ours(&unit_file)?;
    ours(&config)?;
    // Refused now, before anything is done.
    linux::collector_file(machine).map_err(refused)?;
    let running = || linux::service_active(machine, proxy::SERVICE);
    if hand_made.symlink_metadata().is_ok() || (!installed && running().await == Ok(true)) {
        return Err(refused(format!(
            "a {} that spillway-env did not make exists: stop and remove it first",
            proxy::SERVICE
        )));
    }
    let values = values(&current, options)?;
    let image = options.image.as_deref().unwrap_or(proxy::DEFAULT_IMAGE);
    let image =
        ImageRef::new(image).map_err(|e| ContractError::invalid(format!("--image: {e}")))?;

    let edge = current
        .get(settings::EDGE_NETWORK)
        .unwrap_or(engine::DEFAULT_EDGE_NETWORK);
    let edge = NetworkName::new(edge).map_err(|e| runtime(e.to_string()))?;
    let engine = engine::build_for_changes(machine, &current)?;
    let engine_failed = |e: spillway_engine::EngineError| runtime(e.to_string());
    if !engine.capabilities().await.map_err(engine_failed)?.rootless {
        return Err(refused("the container engine is not rootless"));
    }

    let store = super::store(machine)?;
    {
        let _environment = store.lock_environment()?;
        super::write_settings(machine, &values)?;
    }
    let settings = Settings::load(machine);
    let name = settings.get(settings::ENV_NAME).unwrap_or(DEFAULT_NAME);
    let labels = Labels::new(ObjectKind::Infra, name).map_err(engine_failed)?;
    let network = NetworkSpec {
        name: edge.clone(),
        labels,
        internal: false,
    };
    engine
        .ensure_network(&network)
        .await
        .map_err(engine_failed)?;
    let image = engine
        .ensure_image(&image, PullPolicy::Missing)
        .await
        .map_err(engine_failed)?;

    let text = |path: &PathBuf| {
        path.to_str()
            .map(str::to_string)
            .ok_or_else(|| super::internal("the home folder is not valid UTF-8"))
    };
    let (config_text, routes_text) = (text(&config)?, text(&routes)?);
    let port = settings.proxy_port();
    let unit = engine::proxy_unit(&ProxyUnit {
        name: proxy::UNIT,
        container_name: proxy::CONTAINER,
        marker: proxy::MARKER,
        image: &image,
        network: &edge,
        host_port: port,
        container_port: proxy::CONTAINER_PORT,
        mounts: &[
            (&config_text, proxy::CONFIG_TARGET),
            (&routes_text, proxy::ROUTES_TARGET),
        ],
    })?;
    let write = |file: &Path, content: &str| {
        write_atomically(file, content.as_bytes(), 0o644)
            .map_err(|e| runtime(format!("cannot write {}: {e}", file.display())))
    };
    create_private_dir(&routes).map_err(|e| runtime(format!("cannot create {e}")))?;
    write(&config, &proxy::static_config())?;
    write(&unit_file, &unit.content)?;
    start(machine, &unit.service, port).await?;
    linux::install_collector(machine).await.map_err(runtime)?;

    let url = settings.url("localhost");
    let settings_file = match &settings.source {
        Source::Read(file) => file.display().to_string(),
        _ => String::new(),
    };
    let unit_file = unit_file.display().to_string();
    let roles = settings.get(settings::ROLES).unwrap_or_default();
    Ok(Answer::Other {
        json: json!({
            "name": name,
            "settings": settings_file,
            "roles": roles,
            "unit": unit_file,
            "proxy": url,
            "collector": linux::COLLECTOR_UNIT,
        }),
        text: [
            row("NAME", name),
            row("SETTINGS", &settings_file),
            row("ROLES", roles),
            row("UNIT", &unit_file),
            row("PROXY", &url),
            row("COLLECTOR", linux::COLLECTOR_UNIT),
        ]
        .concat(),
    })
}

/// Debug builds let the tests shorten the wait.
fn proxy_wait() -> Duration {
    #[cfg(debug_assertions)]
    if let Ok(seconds) = std::env::var("SPILLWAY_TEST_WAIT_SECONDS") {
        if let Ok(seconds) = seconds.parse() {
            return Duration::from_secs(seconds);
        }
    }
    PROXY_WAIT
}

/// Start (or restart) the unit and wait for the proxy to answer on the loopback.
async fn start(machine: &Machine, service: &str, port: u16) -> Result<(), ContractError> {
    for args in [&["daemon-reload"][..], &["restart", service]] {
        linux::service_control(machine, args)
            .await
            .map_err(|why| runtime(format!("{why}; see journalctl --user -u {service}")))?;
    }
    let started = Instant::now();
    loop {
        // Any status: there is no route yet.
        if route::probe(machine, "localhost", false, port)
            .await
            .is_some()
        {
            break;
        }
        if started.elapsed() >= proxy_wait() {
            return Err(runtime(format!(
                "nothing answers on 127.0.0.1:{port}: see journalctl --user -u {service}"
            )));
        }
        tokio::time::sleep(RETRY).await;
    }
    match linux::service_active(machine, service).await {
        Ok(true) => Ok(()),
        _ => Err(runtime(format!(
            "{service} is not active: see journalctl --user -u {service}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_checked_before_anything_is_done() {
        let options = Options::parse(&["--name", "laptop", "--port", "9000"]).unwrap();
        assert_eq!(options.name.as_deref(), Some("laptop"));
        assert_eq!(options.port.as_deref(), Some("9000"));
        for bad in [
            &["x"][..],
            &["--name"],
            &["--name", "Not Valid"],
            &["--port", "0"],
            &["--operator", "a\nSPILLWAY_ROOT=/"],
            &["--port", "1", "--port", "2"],
        ] {
            assert!(Options::parse(bad).is_err(), "{bad:?}");
        }
    }
}
