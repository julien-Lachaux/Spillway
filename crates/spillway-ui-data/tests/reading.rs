//! The last known runs and worktrees of a silent environment.

use spillway_ui_data::{reading, Kind, Store};

#[test]
fn a_silent_environment_answers_with_its_last_answer_and_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s/ui.sqlite");
    let store = Store::open(&path).unwrap();
    let ask = |store: &Store, answer: Option<Vec<String>>, now| {
        reading(store, "a", Kind::Runs, answer, now).unwrap()
    };

    assert_eq!(ask(&store, None, 10), None);

    let current = ask(&store, Some(vec!["run-1".into()]), 20).unwrap();
    assert_eq!(current.observed_at, None);

    let old = ask(&Store::open(&path).unwrap(), None, 30).unwrap();
    assert_eq!(old.items, ["run-1"]);
    assert_eq!(old.observed_at.as_deref(), Some("1970-01-01T00:00:20Z"));

    // An empty answer is an answer: it replaces what was there, and is not "unknown".
    ask(&store, Some(Vec::new()), 40);
    assert!(ask(&store, None, 50).unwrap().items.is_empty());

    // Each kind and each environment has its own.
    let other: Option<_> = reading::<String>(&store, "a", Kind::Worktrees, None, 60).unwrap();
    assert_eq!(other, None);
}
