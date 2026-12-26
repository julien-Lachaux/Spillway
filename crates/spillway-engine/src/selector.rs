//! Which objects to list. No engine-specific filter string crosses the trait.

use std::collections::BTreeMap;

use crate::labels::check_label;
use crate::EngineError;

/// Matches `base` itself, and names that start with `base` followed by one of `separators`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameRule {
    base: String,
    separators: Vec<char>,
}

impl NameRule {
    /// `base` must not be empty: an empty base would match every object.
    pub fn new(base: &str, separators: &[char]) -> Result<Self, EngineError> {
        if base.is_empty() {
            return Err(EngineError::InvalidSpec("name rule: empty base".into()));
        }
        Ok(Self {
            base: base.to_string(),
            separators: separators.to_vec(),
        })
    }

    pub fn matches(&self, name: &str) -> bool {
        match name.strip_prefix(self.base.as_str()) {
            Some("") => true,
            Some(rest) => rest.starts_with(self.separators.as_slice()),
            None => false,
        }
    }
}

/// A conjunction of `label = value` and at most one name rule. Empty only when built with
/// [`Selector::all`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selector {
    labels: Vec<(String, String)>,
    name: Option<NameRule>,
}

impl Selector {
    /// Every object: to look at what is around a workspace, never to remove anything.
    pub fn all() -> Self {
        Self {
            labels: Vec::new(),
            name: None,
        }
    }

    pub fn label(key: &str, value: &str) -> Result<Self, EngineError> {
        Self {
            labels: Vec::new(),
            name: None,
        }
        .and_label(key, value)
    }

    pub fn name(rule: NameRule) -> Self {
        Self {
            labels: Vec::new(),
            name: Some(rule),
        }
    }

    pub fn and_label(mut self, key: &str, value: &str) -> Result<Self, EngineError> {
        check_label(key, value)?;
        self.labels.push((key.to_string(), value.to_string()));
        Ok(self)
    }

    pub fn and_name(mut self, rule: NameRule) -> Self {
        self.name = Some(rule);
        self
    }

    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }

    /// Adapters apply this to what the engine listed, whatever filter they passed to it.
    pub fn matches(&self, name: &str, labels: &BTreeMap<String, String>) -> bool {
        self.labels.iter().all(|(k, v)| labels.get(k) == Some(v))
            && self.name.as_ref().is_none_or(|rule| rule.matches(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_separator_is_mandatory() {
        let rule = NameRule::new("ws-demo", &['-', '_']).unwrap();
        for yes in ["ws-demo", "ws-demo-web", "ws-demo_data"] {
            assert!(rule.matches(yes), "{yes}");
        }
        for no in ["ws-demo2", "ws-demo.x", "ws-dem", "xws-demo", ""] {
            assert!(!rule.matches(no), "{no}");
        }
        assert!(NameRule::new("", &['-']).is_err());
    }

    #[test]
    fn labels_and_name_are_a_conjunction() {
        let selector = Selector::label("a", "1")
            .unwrap()
            .and_name(NameRule::new("x", &['-']).unwrap());
        let labels = BTreeMap::from([("a".to_string(), "1".to_string())]);
        assert!(selector.matches("x-1", &labels));
        assert!(!selector.matches("y", &labels));
        assert!(!selector.matches("x-1", &BTreeMap::new()));
    }
}
