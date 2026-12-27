//! Shared code of the Spillway binaries: the types of the contract between
//! `spillway`, `spillway-orchestrator` and `spillway-env`, and the version.

pub mod approval;
pub mod contract;
pub mod envelope;
pub mod environment;
pub mod group;
pub mod identity;
pub mod operator;
pub mod release;
pub mod repository;
pub mod request;
pub mod secrets;
pub mod text;
pub mod workspace;

/// The version shared by every binary of the workspace (one repo, one version).
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_a_semver() {
        let v = version();
        let parts: Vec<&str> = v.split('.').collect();
        assert_eq!(parts.len(), 3, "version {v} is not semver");
        assert!(parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())));
    }
}
