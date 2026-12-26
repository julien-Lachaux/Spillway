//! Labels: how Spillway finds the objects it created.

use std::collections::BTreeMap;

use crate::EngineError;

pub const LABEL_KIND: &str = "io.spillway.kind";
pub const LABEL_ENVIRONMENT: &str = "io.spillway.environment";
pub const LABEL_PROJECT: &str = "io.spillway.project";
pub const LABEL_WORKSPACE: &str = "io.spillway.workspace";
pub const LABEL_RUN: &str = "io.spillway.run";

/// Value of [`LABEL_KIND`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    Workspace,
    Agent,
    Run,
    /// Shared infrastructure (edge network, proxy). Never removed by a workspace cleanup.
    Infra,
}

impl ObjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Agent => "agent",
            Self::Run => "run",
            Self::Infra => "infra",
        }
    }
}

/// The labels of an object Spillway creates. Kind and environment are always present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labels(BTreeMap<String, String>);

impl Labels {
    pub fn new(kind: ObjectKind, environment: &str) -> Result<Self, EngineError> {
        Self(BTreeMap::new())
            .insert(LABEL_KIND, kind.as_str())?
            .insert(LABEL_ENVIRONMENT, environment)
    }

    /// Add a label. Kind and environment cannot be replaced.
    pub fn with(self, key: &str, value: &str) -> Result<Self, EngineError> {
        if matches!(key, LABEL_KIND | LABEL_ENVIRONMENT) {
            return Err(EngineError::InvalidSpec(format!(
                "label {key} is set by Labels::new"
            )));
        }
        self.insert(key, value)
    }

    fn insert(mut self, key: &str, value: &str) -> Result<Self, EngineError> {
        check_label(key, value)?;
        self.0.insert(key.to_string(), value.to_string());
        Ok(self)
    }

    pub fn as_map(&self) -> &BTreeMap<String, String> {
        &self.0
    }
}

pub(crate) fn check_label(key: &str, value: &str) -> Result<(), EngineError> {
    let key_ok = (1..=253).contains(&key.len())
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '/'));
    if !key_ok {
        return Err(EngineError::InvalidSpec(
            "label key: expected a-z 0-9 . - / starting with a letter".into(),
        ));
    }
    if value.is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
        return Err(EngineError::InvalidSpec(format!(
            "label {key}: expected 1 to 1024 bytes without control characters"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_and_environment_are_always_there() {
        let labels = Labels::new(ObjectKind::Run, "dev-1")
            .unwrap()
            .with(LABEL_RUN, "42")
            .unwrap();
        assert_eq!(labels.as_map()[LABEL_KIND], "run");
        assert_eq!(labels.as_map()[LABEL_ENVIRONMENT], "dev-1");
        assert!(labels.with(LABEL_KIND, "infra").is_err());
        assert!(Labels::new(ObjectKind::Run, "").is_err());
    }

    #[test]
    fn hostile_labels_are_refused() {
        for (key, value) in [
            ("", "x"),
            ("A", "x"),
            ("a=b", "x"),
            ("a", "x\ny"),
            ("-a", "x"),
        ] {
            assert!(check_label(key, value).is_err(), "{key:?}={value:?}");
        }
    }
}
