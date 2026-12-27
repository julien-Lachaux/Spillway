//! `environment.info`, `environment.check` and `environment.stats`.

use std::path::Path;
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{
    Check, CheckId, CheckReport, EnvironmentInfo, EnvironmentStats, Kind, Limits, Role, Usage,
    Warning,
};
use spillway_engine::{clean_text, ContainerEngine, EngineCheck, EngineError};

use crate::machine::Machine;
use crate::projects::Trust;
use crate::sandbox::{sandbox, Sandbox, Tools};
use crate::settings::{self, Settings, Source};
use crate::trust::Trusted;
use crate::workspaces::git::Git;
use crate::workspaces::{approval, route};
use crate::{identity, linux, process, projects, requests, runs};

/// The engine's entry about the network shared with the proxy.
const EDGE_NETWORK_CHECK: &str = "edge-network";
const PROXY_SERVICE: &str = "traefik.service";
/// The runner is reached over SSH.
const RUNNER_LIMIT: Duration = Duration::from_secs(20);
/// Exit status of `runq-remote` when the runner does not answer.
const RUNNER_UNREACHABLE: i32 = 69;
const MAX_MESSAGE_CHARS: usize = 500;

pub fn info(
    machine: &Machine,
    settings: &Settings,
    engine: &dyn ContainerEngine,
) -> Result<EnvironmentInfo, ContractError> {
    let missing = settings.missing(&[settings::ENV_NAME, settings::DEV_DOMAIN]);
    let (Some(name), true) = (settings.get(settings::ENV_NAME), missing.is_empty()) else {
        return Err(not_configured(settings, &missing));
    };
    let remote = settings.kind == Kind::Remote;
    let roles = settings.roles();
    let mut warnings = Vec::new();
    if let Some(root) = isolation_root(machine, settings) {
        let modes = projects::isolation_modes(&root);
        if modes.mixed() {
            warnings.push(Warning {
                code: "isolation_mixed".into(),
                message: modes.message(),
            });
        }
    }
    Ok(EnvironmentInfo {
        name: name.into(),
        kind: settings.kind,
        roles,
        runner: attached_runner(settings).map(Into::into),
        os: linux::os_name(machine),
        engine: Some(engine.kind().as_str().into()),
        version: spillway_common::version().into(),
        domain: match settings.get(settings::DEV_DOMAIN) {
            Some(domain) if remote => domain.into(),
            _ => "localhost".into(),
        },
        url_scheme: if remote { "https" } else { "http" }.into(),
        limits: limits(settings),
        usage: Usage {
            workspaces: stored_workspaces(machine),
        },
        auto_update: settings.auto_update(),
        update: match remote {
            true => requests::update_status(machine),
            false => requests::local_update_status(machine),
        },
        operator_set: settings.get(settings::OPERATOR).is_some(),
        warnings,
    })
}

pub fn limits(settings: &Settings) -> Limits {
    let remote = settings.kind == Kind::Remote;
    let runs = settings.roles().is_some_and(|r| r.contains(&Role::Runner));
    Limits {
        max_workspaces: settings.count(settings::MAX_WORKSPACES),
        ceiling: remote.then(|| settings.count(settings::MAX_WORKSPACES_CEILING)),
        max_runs: runs.then(|| settings.count(settings::MAX_RUNS)),
        runs_ceiling: runs.then(|| settings.count(settings::MAX_RUNS_CEILING)),
        editable: !remote,
    }
}

fn not_configured(settings: &Settings, missing: &[&str]) -> ContractError {
    let error = |message: String| ContractError::new(ErrorCode::NotConfigured, message);
    match &settings.source {
        Source::Missing => error("this environment has no settings file".into()),
        Source::Unreadable(file, why) => error(format!("cannot read {}: {why}", file.display()))
            .detail("file", file.display().to_string()),
        Source::Read(file) => error(format!(
            "missing or invalid in {}: {}",
            file.display(),
            missing.join(", ")
        ))
        .detail("file", file.display().to_string())
        .detail("missing", missing.to_vec()),
    }
}

/// Number of stored workspaces, one state file each, as the Bash `spillway-env` counts them. The
/// content of the files is not read. `None` when it cannot be known.
fn stored_workspaces(machine: &Machine) -> Option<u32> {
    let dir = machine.in_home(".local/state/spillway/workspaces")?;
    match std::fs::read_dir(dir) {
        Ok(entries) => {
            let mut count = 0;
            for entry in entries {
                if entry
                    .ok()?
                    .path()
                    .extension()
                    .is_some_and(|e| e == "workspace")
                {
                    count += 1;
                }
            }
            Some(count)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
        Err(_) => None,
    }
}

/// Only a `dev` environment offloads its runs.
fn attached_runner(settings: &Settings) -> Option<&str> {
    settings
        .get(settings::RUNNER)
        .filter(|_| settings.may_have_role(Role::Dev))
}

/// Where to look for projects, when the environment may have some.
fn isolation_root(machine: &Machine, settings: &Settings) -> Option<std::path::PathBuf> {
    settings
        .projects_root(machine)
        .filter(|_| settings.may_have_role(Role::Dev))
}

pub async fn stats(machine: &Machine) -> Result<EnvironmentStats, ContractError> {
    linux::stats(machine)
        .await
        .map_err(|why| ContractError::new(ErrorCode::Internal, why))
}

/// Every check that applies. A failure is an entry, never an error: this command must answer on
/// a broken environment.
pub async fn check(
    machine: &Machine,
    settings: &Settings,
    engine: &dyn ContainerEngine,
) -> CheckReport {
    let runner = attached_runner(settings);
    let (engine, service, identity, runner, collector) = tokio::join!(
        engine.check(),
        async {
            match settings.may_have_role(Role::Dev) {
                true => Some(linux::service_active(machine, PROXY_SERVICE).await),
                false => None,
            }
        },
        check_identity(machine, settings),
        async {
            match runner {
                Some(name) => Some(check_runner(machine, name).await),
                None => None,
            }
        },
        linux::service_active(machine, linux::COLLECTOR_UNIT),
    );
    let isolation = match isolation_root(machine, settings) {
        Some(root) => Some(check_isolation(machine, settings, &root).await),
        None => None,
    };
    let approvals = approval::state(machine, settings)
        .filter(|_| settings.may_have_role(Role::Dev))
        .map(|state| match state {
            Ok(()) => entry(
                CheckId::Approvals,
                true,
                "approvals belong to the operator account",
            ),
            Err(why) => entry(
                CheckId::Approvals,
                false,
                format!("no project command can run: {why}; root runs `spillway-env setup`"),
            ),
        });
    let mut proxy = service.map(|service| check_proxy(service, &engine));
    // The local proxy is on a port of the loopback, which is where the URLs lead.
    if let Some(check) = proxy
        .as_mut()
        .filter(|c| c.ok && settings.kind == Kind::Local)
    {
        let port = settings.proxy_port();
        if route::probe(machine, "localhost", false, port)
            .await
            .is_none()
        {
            let message = format!("{PROXY_SERVICE} is active but 127.0.0.1:{port} does not answer");
            *check = entry(CheckId::Proxy, false, message);
        }
    }
    let queue = settings.declares(Role::Runner).then(|| {
        let state = runs::check(machine, settings);
        let ok = state.is_ok();
        entry(CheckId::Queue, ok, state.unwrap_or_else(|why| why))
    });
    let mut checks = vec![check_settings(settings), check_engine(&engine)];
    checks.extend(
        [proxy, Some(identity), runner, queue, isolation, approvals]
            .into_iter()
            .flatten(),
    );
    checks.push(check_collector(collector));
    CheckReport { checks }
}

fn entry(id: CheckId, ok: bool, message: impl AsRef<str>) -> Check {
    Check {
        id,
        ok,
        message: clean_text(message.as_ref(), MAX_MESSAGE_CHARS),
    }
}

/// The modes of the projects, and that the sandbox works here when one of them asks for it.
async fn check_isolation(machine: &Machine, settings: &Settings, root: &Path) -> Check {
    let modes = projects::isolation_modes(root);
    let mut faults = Vec::new();
    if modes.sandbox > 0 {
        if let Err(why) = sandbox(machine).check().await {
            faults.push(format!("the sandbox does not work: {why}"));
        }
        faults.extend(Tools::load(machine, settings.kind, root).err());
    }
    let trusted = Trusted::load(machine, settings);
    faults.extend(
        trusted
            .problem
            .iter()
            .map(|why| format!("the trusted repositories cannot be told: {why}")),
    );
    let trust = match Git::new(machine) {
        Ok(git) => projects::trust(&trusted, root, &git).await,
        Err(why) => {
            faults.push(why.message);
            Trust::default()
        }
    };
    if !trust.without_agents.is_empty() {
        faults.push(format!(
            "no agent runs for these until they are in a sandbox or a container, or trusted (spillway-env trust add): {}",
            trust.without_agents.join(", ")
        ));
    }
    let ok = faults.is_empty() && !modes.mixed();
    // Not a fault: a repository may be trusted before it is cloned.
    if !trust.absent.is_empty() {
        faults.push(format!(
            "trusted but not on this environment: {}",
            trust.absent.join(", ")
        ));
    }
    if trusted.replaces_setting(settings) {
        faults.push(format!(
            "{} is no longer read, the list of the operator account replaces it: remove it",
            settings::TRUSTED_REPOS
        ));
    }
    faults.push(modes.message());
    entry(CheckId::Isolation, ok, faults.join("; "))
}

fn check_settings(settings: &Settings) -> Check {
    let id = CheckId::Settings;
    let file = match &settings.source {
        Source::Missing => return entry(id, false, "no settings file"),
        Source::Unreadable(file, why) => {
            return entry(id, false, format!("cannot read {}: {why}", file.display()))
        }
        Source::Read(file) => file.display(),
    };
    let missing = settings.missing(&[settings::ENV_NAME, settings::DEV_DOMAIN, settings::OPERATOR]);
    let mut faults = settings.problems.clone();
    if !missing.is_empty() {
        faults.push(format!("not set: {}", missing.join(", ")));
    }
    if !settings.unknown.is_empty() {
        faults.push(format!(
            "names this version does not know, without effect: {}",
            settings.unknown.join(", ")
        ));
    }
    let mut message = if faults.is_empty() {
        format!("{file} is complete")
    } else {
        format!("{file}: {}", faults.join("; "))
    };
    if !settings.deprecated.is_empty() {
        message.push_str("; deprecated names: ");
        message.push_str(&settings.deprecated_names());
    }
    entry(id, faults.is_empty(), message)
}

/// All the engine's entries in one, except the network that belongs to the proxy.
fn check_engine(result: &Result<Vec<EngineCheck>, EngineError>) -> Check {
    let id = CheckId::Engine;
    let entries: Vec<_> = match result {
        Ok(entries) => entries
            .iter()
            .filter(|e| e.id != EDGE_NETWORK_CHECK)
            .collect(),
        Err(error) => return entry(id, false, error.to_string()),
    };
    let failed: Vec<_> = entries.iter().filter(|e| !e.ok).collect();
    let shown = if failed.is_empty() {
        entries.iter().collect()
    } else {
        failed.clone()
    };
    let messages: Vec<_> = shown.iter().map(|e| e.message.as_str()).collect();
    entry(
        id,
        failed.is_empty() && !entries.is_empty(),
        messages.join("; "),
    )
}

fn check_proxy(
    service: Result<bool, String>,
    engine: &Result<Vec<EngineCheck>, EngineError>,
) -> Check {
    let id = CheckId::Proxy;
    match service {
        Err(why) => return entry(id, false, format!("{PROXY_SERVICE}: {why}")),
        Ok(false) => return entry(id, false, format!("{PROXY_SERVICE} is not active")),
        Ok(true) => {}
    }
    // Without its network the proxy runs but reaches no workspace.
    let entries = engine.as_deref().unwrap_or_default();
    match entries.iter().find(|e| e.id == EDGE_NETWORK_CHECK && !e.ok) {
        Some(network) => entry(id, false, &network.message),
        None => entry(id, true, format!("{PROXY_SERVICE} is active")),
    }
}

/// A stopped collector leaves gaps in `environment.history`; nothing else depends on it.
fn check_collector(service: Result<bool, String>) -> Check {
    let id = CheckId::Metrics;
    let unit = linux::COLLECTOR_UNIT;
    match service {
        Ok(true) => entry(id, true, format!("{unit} is active")),
        Ok(false) => entry(
            id,
            false,
            format!("{unit} is not active (install it with `spillway-env metrics install`)"),
        ),
        Err(why) => entry(id, false, format!("{unit}: {why}")),
    }
}

/// What `identity.setup` leaves. The addresses are never shown.
async fn check_identity(machine: &Machine, settings: &Settings) -> Check {
    let id = CheckId::Identity;
    let status = match identity::status(machine, settings).await {
        Ok(status) => status,
        Err(error) => return entry(id, false, error.message),
    };
    let missing: Vec<_> = [
        (status.operator_set, "the operator's name"),
        (status.use_config_only, "user.useConfigOnly"),
        (status.emails.github, "the github e-mail address"),
        (status.emails.gitlab, "the gitlab e-mail address"),
    ]
    .into_iter()
    .filter_map(|(set, what)| (!set).then_some(what))
    .collect();
    if missing.is_empty() {
        entry(id, true, "the operator's Git identity is configured")
    } else {
        entry(id, false, format!("not set: {}", missing.join(", ")))
    }
}

async fn check_runner(machine: &Machine, name: &str) -> Check {
    let id = CheckId::Runner;
    // Installed per account by the run queue's client setup.
    let program = match &machine.programs {
        Some(dir) => Some(dir.join("runq-remote")),
        None => machine.in_home(".local/bin/runq-remote"),
    };
    let Some(program) = program.filter(|p| p.is_file()) else {
        return entry(id, false, "runq-remote is not installed");
    };
    match process::run(machine, &program, &["status"], RUNNER_LIMIT).await {
        Ok(done) if done.code == Some(0) => entry(id, true, format!("{name} answers")),
        Ok(done) if done.code == Some(RUNNER_UNREACHABLE) => {
            entry(id, false, format!("{name} is unreachable"))
        }
        Ok(_) => entry(id, false, format!("{name}: `runq status` failed")),
        Err(why) => entry(id, false, format!("{name}: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spillway_engine::testing::{FakeEngine, Op};
    use spillway_engine::NetworkName;

    fn engine(edge_present: bool) -> FakeEngine {
        let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
        if edge_present {
            engine.add_network("edge", &[]).unwrap();
        }
        engine
    }

    fn block<T>(work: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(work)
    }

    #[test]
    fn the_engine_entries_become_one_check() {
        let fake = engine(false);
        let check = check_engine(&block(fake.check()));
        // The missing network is the proxy's problem.
        assert!(check.ok, "{}", check.message);

        fake.set_capabilities(|c| c.rootless = false);
        let check = check_engine(&block(fake.check()));
        assert_eq!((check.id, check.ok), (CheckId::Engine, false));

        let down = EngineError::Unavailable("no\u{1b}[31m answer".into());
        fake.fail_next(Op::Check, None, down);
        let check = check_engine(&block(fake.check()));
        assert!(!check.ok);
        assert_eq!(check.message, "container engine unavailable: no[31m answer");

        assert!(!check_engine(&Ok(Vec::new())).ok, "no entry proves nothing");
    }

    #[test]
    fn the_proxy_needs_its_service_and_its_network() {
        let present = block(engine(true).check());
        let absent = block(engine(false).check());
        assert!(check_proxy(Ok(true), &present).ok);
        assert!(!check_proxy(Ok(true), &absent).ok);
        assert!(!check_proxy(Ok(false), &present).ok);
        let check = check_proxy(Err("no answer".into()), &present);
        assert_eq!(check.message, "traefik.service: no answer");
    }
}
