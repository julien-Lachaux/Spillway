//! `environment.request-update|roles|runner` on a local environment: the operator owns its
//! files, so they are applied at once, under the refusal rules of [`crate::requests`].

use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Role;
use spillway_common::request::Request;

use crate::install::Local;
use crate::machine::Machine;
use crate::repo::layout;
use crate::requests::{self, Asked, Facts};
use crate::settings::{self, Settings, Source};
use crate::update;

const ORCHESTRATOR: &str = "spillway-orchestrator";

/// Returns what was applied.
pub async fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<(&'static str, Value), ContractError> {
    let asked = requests::asked(request)?;
    if !matches!(settings.source, Source::Read(_)) {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "no readable settings file: run spillway-env setup",
        ));
    }
    layout::check_layout(machine, settings)?;
    check(machine, settings, &asked)?;
    match &asked {
        Asked::Update(version) => update::local::update(machine, version).await?,
        Asked::Roles(roles) => set_roles(machine, settings, roles).await?,
        Asked::Runner(name) => match name {
            Some(name) => super::write_settings(machine, &[(settings::RUNNER, name.clone())])?,
            None => super::remove_setting(machine, settings::RUNNER)?,
        },
        // `request-limit` has its own way in.
        Asked::MaxWorkspaces(_) | Asked::MaxRuns(_) => {
            return Err(ContractError::new(
                ErrorCode::Internal,
                "a limit is not a request here",
            ))
        }
    }
    Ok((asked.kind().name(), json!(asked.value())))
}

fn check(machine: &Machine, settings: &Settings, asked: &Asked) -> Result<(), ContractError> {
    let home = machine
        .home
        .as_deref()
        .ok_or_else(|| ContractError::new(ErrorCode::Internal, "the home folder is not known"))?;
    requests::validate(asked, settings, &Facts::read(machine, settings, home)).map_err(
        |mut error| {
            // The rule is the same; who attaches a runner is not.
            if matches!(asked, Asked::Runner(Some(_))) && error.code == ErrorCode::UpdateRefused {
                error.message = "this environment cannot verify that it is a runner: attach it, \
                             then set SPILLWAY_RUNNER in environment.conf"
                    .into();
            }
            error
        },
    )
}

/// `sensei` is what this environment is, not something requested: it stays. The orchestrator's
/// binary follows its role.
async fn set_roles(
    machine: &Machine,
    settings: &Settings,
    asked: &[Role],
) -> Result<(), ContractError> {
    let had = |role| settings.roles().is_some_and(|r| r.contains(&role));
    let wanted = asked.contains(&Role::Orchestrator);
    if wanted {
        // Before the role is declared: without the binary it is not.
        update::local::add(machine, ORCHESTRATOR).await?;
    }
    let mut roles: Vec<&str> = Vec::new();
    if had(Role::Sensei) {
        roles.push(Role::Sensei.as_str());
    }
    roles.extend(asked.iter().map(|r| r.as_str()));
    {
        // No workspace appears between the count and the write.
        let store = super::store(machine)?;
        let _environment = store.lock_environment()?;
        check(machine, settings, &Asked::Roles(asked.to_vec()))?;
        super::write_settings(machine, &[(settings::ROLES, roles.join(","))])?;
    }
    if !wanted {
        remove_orchestrator(machine)?;
    }
    Ok(())
}

/// Only the file that was installed by Spillway is removed.
fn remove_orchestrator(machine: &Machine) -> Result<(), ContractError> {
    let Some(local) = Local::of(machine) else {
        return Ok(());
    };
    let file = local.dir.join(ORCHESTRATOR);
    if file.symlink_metadata().is_err() {
        return Ok(());
    }
    if !local
        .ours()
        .is_ok_and(|names| names.contains(&ORCHESTRATOR))
    {
        crate::log(&format!(
            "{} is left in place: it is not a file Spillway installed",
            file.display()
        ));
        return Ok(());
    }
    std::fs::remove_file(&file).map_err(|e| {
        ContractError::new(
            ErrorCode::RuntimeError,
            format!("cannot remove {}: {e}", file.display()),
        )
    })
}
