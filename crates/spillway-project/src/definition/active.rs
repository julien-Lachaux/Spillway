//! Changing which agents a project has, in the text of its definition. The rest of the file, its
//! comments and its order stay as they are.

use std::collections::BTreeMap;

use toml_edit::{value, DocumentMut, Item, Table};

use super::isolation::problem;
use super::{agent_settings, Problem};
use crate::catalog::{self, Kind};

/// The definition with these agents active or not. Only what changes is written; an entry that
/// would say what Spillway deduces anyway is removed. Refused when the file, or what it would
/// become, is not valid.
pub fn set_active_agents(
    text: &str,
    wanted: &BTreeMap<String, bool>,
) -> Result<String, Vec<Problem>> {
    // First, so that the problems found are the file's own.
    agent_settings(text)?;
    let unusable = |_| {
        problem(
            "invalid_toml",
            "the definition cannot be edited",
            "Edit it by hand.",
        )
    };
    let tree = toml::from_str(text).map_err(|_| unusable(()))?;
    let mut document: DocumentMut = text.parse().map_err(|_| unusable(()))?;
    let now = catalog::deduce(&tree);
    let automatic = catalog::deduce_without_overrides(&tree);
    for (item, own) in now.iter().zip(&automatic) {
        let Some(active) = wanted.get(item.key).filter(|_| item.kind == Kind::Agent) else {
            continue;
        };
        if *active != item.active {
            write(&mut document, item.key, *active, own.active);
        }
    }
    let changed = document.to_string();
    agent_settings(&changed)?;
    Ok(changed)
}

fn write(document: &mut DocumentMut, key: &str, enabled: bool, automatic: bool) {
    if let Some(agents) = document.get_mut("agents").and_then(Item::as_table_like_mut) {
        // The project says nothing of it any more, unless its entry holds something else: the
        // schema wants `enabled` there.
        let alone = |entry: &Item| {
            entry
                .as_table_like()
                .is_some_and(|e| e.iter().all(|(name, _)| name == "enabled"))
        };
        if enabled == automatic && agents.get(key).is_some_and(alone) {
            agents.remove(key);
            return;
        }
    }
    let agents = document.entry("agents").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    if agents.is_table() && agents.get(key).is_none() {
        agents[key] = Item::Table(Table::new());
    }
    let place = &mut agents[key]["enabled"];
    let mut new = value(enabled);
    if let (Some(new), Some(old)) = (new.as_value_mut(), place.as_value()) {
        *new.decor_mut() = old.decor().clone();
    }
    *place = new;
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str =
        "schema_version = 1 # kept\nlanguages = [\"C\"]\n\n[project]\nname = \"demo\"\n";

    fn set(text: &str, wanted: &[(&str, bool)]) -> String {
        let wanted = wanted.iter().map(|(k, on)| (k.to_string(), *on)).collect();
        set_active_agents(text, &wanted).unwrap()
    }

    fn active(text: &str, key: &str) -> bool {
        let items = catalog::deduce(&toml::from_str(text).unwrap());
        items.iter().find(|i| i.key == key).unwrap().active
    }

    #[test]
    fn only_what_differs_from_the_deduction_is_written() {
        // No remote: `review-pr` is off by itself.
        let same = [("fixer", true), ("review-pr", false)];
        assert_eq!(set(HEAD, &same), HEAD);
        let off = set(HEAD, &[("fixer", false), ("review-pr", true)]);
        assert!(off.starts_with(HEAD), "{off}");
        assert!(off.contains("[agents.fixer]\nenabled = false\n"), "{off}");
        assert!(!active(&off, "fixer") && active(&off, "review-pr"));
        // Back to what Spillway deduces: nothing is left.
        let back = set(&off, &same);
        assert!(!back.contains("enabled"), "{back}");
        assert!(!back.contains("[agents"), "{back}");
        assert!(active(&back, "fixer") && !active(&back, "review-pr"));
    }

    #[test]
    fn every_way_to_write_the_agents_is_edited_and_the_rest_stays() {
        for agents in [
            "agents = { fixer = { enabled = false, overlay = \"docs/f.md\" } }\n",
            "agents.fixer = { enabled = false, overlay = \"docs/f.md\" }\n",
            "agents.fixer.enabled = false\nagents.fixer.overlay = \"docs/f.md\"\n",
        ] {
            let text = format!("{agents}{HEAD}");
            let on = set(&text, &[("fixer", true), ("dev-back", false)]);
            assert!(active(&on, "fixer") && !active(&on, "dev-back"), "{on}");
            assert!(on.contains("docs/f.md") && on.contains("# kept"), "{on}");
        }
        let text = format!(
            "{HEAD}\n[agents]\nisolation = \"sandbox\"\n\n[agents.fixer]\nenabled = false # why\n"
        );
        let more = set(&text, &[("fixer", false), ("dev-back", false)]);
        assert!(more.contains("enabled = false # why\n"), "{more}");
        assert!(more.contains("isolation = \"sandbox\"\n"), "{more}");
        assert!(!active(&more, "dev-back"));
    }

    #[test]
    fn an_unknown_key_changes_nothing_and_an_invalid_file_is_refused() {
        assert_eq!(
            set(HEAD, &[("isolation", true), ("unit-tests", true)]),
            HEAD
        );
        assert!(set_active_agents("not toml [", &BTreeMap::new()).is_err());
    }
}
