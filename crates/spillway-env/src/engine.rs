//! Builds the container engine from the configuration: the only code of this crate that names an
//! adapter.

use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::podman::{self, PodmanConfig, PodmanEngine};
use spillway_engine::{ContainerEngine, EngineError, NetworkName};

use crate::machine::Machine;
use crate::settings::{self, Settings};

pub const DEFAULT_EDGE_NETWORK: &str = "edge";
/// Reads only, and a person or an interface waits for the answer.
const READ_LIMIT: Duration = Duration::from_secs(15);

/// The engine to read with. Does not contact it.
pub fn build(
    machine: &Machine,
    settings: &Settings,
) -> Result<Box<dyn ContainerEngine>, ContractError> {
    build_with(machine, settings, Some(READ_LIMIT))
}

/// The engine to change a workspace or the environment with: the adapter's own time limit. A
/// busy machine is slow, and giving up there fails an `up` or a `down`, or makes the audit
/// take a healthy container for one it cannot inspect.
pub fn build_for_changes(
    machine: &Machine,
    settings: &Settings,
) -> Result<Box<dyn ContainerEngine>, ContractError> {
    build_with(machine, settings, None)
}

fn build_with(
    machine: &Machine,
    settings: &Settings,
    call_limit: Option<Duration>,
) -> Result<Box<dyn ContainerEngine>, ContractError> {
    let edge = settings
        .get(settings::EDGE_NETWORK)
        .unwrap_or(DEFAULT_EDGE_NETWORK);
    let mut config = PodmanConfig::new(NetworkName::new(edge).map_err(|e| failure(&e))?);
    if let Some(limit) = call_limit {
        config.call_timeout = limit;
    }
    if let Some(dir) = &machine.programs {
        config.program = dir.join("engine");
        config.scope_program = dir.join("systemd-run");
    }
    let engine = PodmanEngine::new(config).map_err(|e| failure(&e))?;
    Ok(Box::new(engine))
}

pub use podman::{ProxyUnit, UnitFile};

/// The unit that keeps the proxy running, in the form of the engine in use.
pub fn proxy_unit(unit: &ProxyUnit<'_>) -> Result<UnitFile, ContractError> {
    podman::proxy_unit(unit).map_err(|e| failure(&e))
}

/// Where [`proxy_unit`] puts the unit of `name`, from the home folder.
pub fn proxy_unit_path(name: &str) -> String {
    podman::unit_path(name)
}

/// Failures of any engine have one code; the variant is a detail.
fn failure(error: &EngineError) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, error.to_string())
        .detail("engine_error", error.variant())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_errors_map_to_the_contract() {
        let error = failure(&EngineError::Timeout("slow".into()));
        assert_eq!(error.code, ErrorCode::RuntimeError);
        assert_eq!(error.details["engine_error"], "timeout");
    }
}
