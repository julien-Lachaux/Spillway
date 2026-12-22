//! `environment.request-limit` on a local environment: the settings file is the operator's own,
//! so the limit is written directly, after the checks the root service makes elsewhere.

use serde_json::Value;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{Kind, Limits, Role};
use spillway_common::request::Request;

use crate::machine::Machine;
use crate::repo::layout;
use crate::settings::{self, Settings, Source};

const WORKSPACES: &str = "max_workspaces";
const RUNS: &str = "max_runs";

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Workspaces(u32),
    Runs(u32),
}

fn asked(request: &Request) -> Result<Asked, ContractError> {
    request.allow_args(&[WORKSPACES, RUNS])?;
    let number = |name: &str| match request.args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| {
                ContractError::invalid(format!("`{name}` must be a whole number"))
                    .detail("argument", name)
            }),
    };
    match (number(WORKSPACES)?, number(RUNS)?) {
        (Some(n), None) => Ok(Asked::Workspaces(n)),
        (None, Some(n)) => Ok(Asked::Runs(n)),
        _ => Err(ContractError::invalid(
            "give one of `max_workspaces` and `max_runs`",
        )),
    }
}

/// Returns the limits as they are afterwards.
pub fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<Limits, ContractError> {
    if settings.kind == Kind::Remote {
        return Err(ContractError::new(
            ErrorCode::UnknownCommand,
            "environment.request-limit is not implemented for remote environments in this version",
        ));
    }
    let asked = asked(request)?;
    if !matches!(settings.source, Source::Read(_)) {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "no readable settings file: run spillway-env setup",
        ));
    }
    layout::check_layout(machine, settings)?;
    let store = super::store(machine)?;
    // No workspace is reserved between the count and the write.
    let _environment = store.lock_environment()?;
    let (key, value) = match asked {
        Asked::Workspaces(max) => {
            let used = store.load_all()?.count();
            if used > max as usize {
                return Err(ContractError::invalid(format!(
                    "{used} workspaces exist: remove some before lowering the limit to {max}"
                ))
                .detail("workspaces", used));
            }
            (settings::MAX_WORKSPACES, max)
        }
        Asked::Runs(max) => {
            if !settings.roles().is_some_and(|r| r.contains(&Role::Runner)) {
                return Err(ContractError::invalid(
                    "max_runs needs the runner role, which this environment does not declare",
                ));
            }
            let ceiling = settings.count(settings::MAX_RUNS_CEILING);
            if max > ceiling {
                return Err(ContractError::new(
                    ErrorCode::LimitAboveCeiling,
                    format!(
                        "{max} is above the ceiling of {ceiling} runs ({})",
                        settings::MAX_RUNS_CEILING
                    ),
                )
                .detail("ceiling", ceiling));
            }
            (settings::MAX_RUNS, max)
        }
    };
    super::write_settings(machine, &[(key, value.to_string())])?;
    Ok(crate::environment::limits(&Settings::load(machine)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use spillway_common::request::Actor;

    fn parse(args: Value) -> Result<Asked, ContractError> {
        asked(&Request {
            command: "environment.request-limit".into(),
            actor: Actor::Operator,
            args: args.as_object().unwrap().clone(),
        })
    }

    #[test]
    fn exactly_one_whole_number_is_asked() {
        assert_eq!(
            parse(json!({"max_workspaces": 6})),
            Ok(Asked::Workspaces(6))
        );
        assert_eq!(parse(json!({"max_runs": 0})), Ok(Asked::Runs(0)));
        for bad in [
            json!({}),
            json!({"max_workspaces": 1, "max_runs": 1}),
            json!({"max_workspaces": -1}),
            json!({"max_workspaces": 1.5}),
            json!({"max_workspaces": "6"}),
            json!({"max_runs": 4294967296u64}),
            json!({"other": 1}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
    }
}
