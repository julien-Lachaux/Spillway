//! Each rule below, at and above its threshold.

use super::*;
use crate::event::{Finish, Review as Round, Start, Tokens};

const NOW: &str = "2026-12-22T12:00:00Z";
const RECENT: &str = "2026-12-21T10:00:00Z";
const OLD: &str = "2026-12-01T10:00:00Z";

/// Four levels: `p/one`; `p/a` then `p/b` (free); `p/c`; and the top `p/top`.
fn matrix(parameters: &str) -> Matrix {
    let mut text = format!("format = 1\n[parameters]\n{parameters}\n");
    for n in 1..=4 {
        text.push_str(&format!("[[levels]]\nnumber = {n}\nmeaning = \"l\"\n"));
    }
    for (id, level) in [("one", 1), ("a", 2), ("b", 2), ("c", 3), ("top", 4)] {
        text.push_str(&format!(
            "[[models]]\nid = \"p/{id}@1\"\nprovider = \"p\"\naccess = \"free\"\nlevel = {level}\n{}",
            if level == 4 { "validation = true\n" } else { "" }
        ));
    }
    Matrix::parse(&text).unwrap()
}

#[derive(Clone, Copy)]
struct Shape {
    at: &'static str,
    outcome: &'static str,
    verdict: Option<&'static str>,
    green: bool,
    tokens: u64,
    picked_by: &'static str,
}

const OK: Shape = Shape {
    at: RECENT,
    outcome: "done",
    verdict: Some("accepted"),
    green: true,
    tokens: 100,
    picked_by: "matrix",
};
const KO: Shape = Shape {
    verdict: Some("rejected"),
    ..OK
};
const OPEN: Shape = Shape {
    verdict: None,
    ..OK
};
const QUOTA: Shape = Shape {
    outcome: "quota",
    verdict: None,
    ..OK
};

#[derive(Default)]
struct History(BTreeMap<String, Attempt>);

impl History {
    /// `count` attempts of `p/<model>@1`, each of its own task.
    fn add(mut self, model: &str, level: u32, count: u64, shape: Shape) -> Self {
        for _ in 0..count {
            let id = format!("a-{:04}", self.0.len());
            let task = format!("T{}", self.0.len());
            self.0
                .insert(id.clone(), attempt(&id, &task, model, level, shape));
        }
        self
    }

    fn run(&self, parameters: &str) -> Report {
        review(&matrix(parameters), &self.0, None, NOW.parse().unwrap())
    }
}

fn attempt(id: &str, task: &str, model: &str, level: u32, shape: Shape) -> Attempt {
    let reviews: Vec<Round> = shape
        .verdict
        .iter()
        .map(|v| Round {
            id: id.into(),
            at: shape.at.into(),
            verdict: (*v).into(),
            reviewer: "operator".into(),
        })
        .collect();
    Attempt {
        start: Start {
            id: id.into(),
            at: shape.at.into(),
            task: task.into(),
            repo: "acme/demo".into(),
            project: None,
            kind: "code".into(),
            level,
            model: format!("p/{model}@1"),
            agent: "dev-back".into(),
            language: "rust".into(),
            lane: "agent".into(),
            picked_by: shape.picked_by.into(),
            escalated_from: None,
            approval: None,
        },
        finish: Some(Finish {
            id: id.into(),
            at: shape.at.into(),
            outcome: shape.outcome.into(),
            tests_first_pass: shape.green,
            attempts: 1,
            escalated: false,
            tokens_in: Tokens::Count(shape.tokens),
            tokens_out: Tokens::Count(0),
        }),
        verdict: shape.verdict.map(String::from),
        reviews,
        duration_seconds: Some(0),
    }
}

fn of(report: &Report, kind: Kind) -> Vec<&Proposal> {
    report.proposals.iter().filter(|p| p.kind == kind).collect()
}

#[test]
fn min_attempts_below_at_and_above() {
    for (n, judged) in [(9, false), (10, true), (11, true)] {
        let report = History::default().add("a", 2, n, KO).run("");
        assert_eq!(
            of(&report, Kind::MoveDown).len(),
            usize::from(judged),
            "{n}"
        );
        let missing = report.not_enough_data.iter().find(|m| m.model == "p/a@1");
        assert_eq!(missing.map(|m| m.attempts), (!judged).then_some(n), "{n}");
    }
    // A placed model never tried is counted too.
    let report = History::default().run("");
    assert_eq!(report.not_enough_data.len(), 5);
    assert!(report.proposals.is_empty());
}

#[test]
fn move_down_only_with_the_upper_bound_under_the_floor() {
    let history = History::default().add("a", 2, 3, OK).add("a", 2, 7, KO);
    let high = stats::wilson(3, 10).unwrap().high;
    for (floor, proposed) in [(high - 0.001, false), (high, false), (high + 0.001, true)] {
        let report = history.run(&format!("min_success = {floor}"));
        assert_eq!(
            of(&report, Kind::MoveDown).len(),
            usize::from(proposed),
            "{floor}"
        );
    }
    let report = history.run("min_success = 0.9");
    let p = of(&report, Kind::MoveDown)[0];
    assert_eq!(p.change, "move from level 2 to level 1");
    assert_eq!(
        (p.attempts.len(), p.figures["attempts"].clone()),
        (10, json!(10))
    );
}

#[test]
fn unreviewed_attempts_never_move_a_model_down() {
    let report = History::default().add("a", 2, 10, OPEN).run("");
    assert!(report.proposals.is_empty(), "{:?}", report.proposals);
}

#[test]
fn no_move_under_level_1_or_out_of_the_top() {
    let report = History::default()
        .add("one", 1, 10, KO)
        .add("top", 4, 10, KO)
        .run("");
    assert!(of(&report, Kind::MoveDown).is_empty());
    let noted: Vec<&str> = report.notes.iter().map(|n| n.model.as_str()).collect();
    assert_eq!(noted, ["p/one@1", "p/top@1"]);
}

#[test]
fn move_up_needs_the_lower_bound_above_the_median() {
    // `a` 10 of 10: lower bound 72%. The median of the level is (100% + b) / 2.
    for (b_ok, proposed) in [(4, true), (5, false)] {
        let report = History::default()
            .add("a", 2, 10, OK)
            .add("b", 2, b_ok, OK)
            .add("b", 2, 10 - b_ok, KO)
            .add("c", 3, 10, OK)
            .run("min_success = 0.01");
        assert_eq!(
            of(&report, Kind::MoveUp).len(),
            usize::from(proposed),
            "{b_ok}"
        );
    }
}

#[test]
fn move_up_needs_a_first_pass_rate_at_least_as_good_as_above() {
    let red = Shape { green: false, ..OK };
    // `c` above has 9 of 10 first passes.
    for (a_green, proposed) in [(8, false), (9, true), (10, true)] {
        let report = History::default()
            .add("a", 2, a_green, OK)
            .add("a", 2, 10 - a_green, red)
            .add("b", 2, 10, KO)
            .add("c", 3, 9, OK)
            .add("c", 3, 1, red)
            .run("min_success = 0.01");
        assert_eq!(
            of(&report, Kind::MoveUp).len(),
            usize::from(proposed),
            "{a_green}"
        );
    }
}

#[test]
fn move_up_needs_peers_a_level_above_and_stays_under_the_top() {
    let alone = History::default().add("a", 2, 10, OK).add("c", 3, 10, OK);
    assert!(of(&alone.run(""), Kind::MoveUp).is_empty());
    let nothing_above = History::default().add("a", 2, 10, OK).add("b", 2, 10, KO);
    assert!(of(&nothing_above.run(""), Kind::MoveUp).is_empty());
    // Level 3 is just under the top.
    let under_top = History::default().add("c", 3, 10, OK).add("top", 4, 10, OK);
    assert!(of(&under_top.run(""), Kind::MoveUp).is_empty());
}

#[test]
fn reorder_only_over_the_swap_margin() {
    for (tokens, proposed) in [(86, false), (85, false), (84, true)] {
        let report = History::default()
            .add("a", 2, 10, OK)
            .add("b", 2, 10, Shape { tokens, ..OK })
            .run("");
        let found = of(&report, Kind::Reorder);
        assert_eq!(found.len(), usize::from(proposed), "{tokens}");
        if let Some(p) = found.first() {
            assert_eq!(p.model.as_deref(), Some("p/b@1"));
            assert_eq!(p.change, "write it before p/a@1 in level 2");
            assert_eq!(p.attempts.len(), 20);
        }
    }
    // Already in the order of the cost, or not enough attempts.
    let right = History::default()
        .add("a", 2, 10, Shape { tokens: 10, ..OK })
        .add("b", 2, 10, OK);
    assert!(of(&right.run(""), Kind::Reorder).is_empty());
    let few = History::default()
        .add("a", 2, 10, OK)
        .add("b", 2, 9, Shape { tokens: 10, ..OK });
    assert!(of(&few.run(""), Kind::Reorder).is_empty());
}

#[test]
fn place_an_unplaced_model_tried_by_the_operator() {
    let tried = Shape {
        picked_by: "operator",
        ..OK
    };
    let failed = Shape {
        picked_by: "operator",
        ..KO
    };
    for (n, proposed) in [(9, false), (10, true), (11, true)] {
        let report = History::default().add("new", 2, n, tried).run("");
        assert_eq!(of(&report, Kind::Place).len(), usize::from(proposed), "{n}");
    }
    // At, under and over the floor of 50%.
    for (ok, proposed) in [(4, false), (5, true), (6, true)] {
        let report = History::default()
            .add("new", 2, ok, tried)
            .add("new", 2, 10 - ok, failed)
            .run("");
        assert_eq!(
            of(&report, Kind::Place).len(),
            usize::from(proposed),
            "{ok}"
        );
        assert_eq!(report.notes.len(), usize::from(!proposed), "{ok}");
    }
    // Not picked by the operator, or at the top level: nothing.
    let other = History::default()
        .add("new", 2, 10, OK)
        .add("x", 4, 10, tried);
    assert!(of(&other.run(""), Kind::Place).is_empty());
    // The lowest level that qualifies, once.
    let twice = History::default()
        .add("new", 3, 10, tried)
        .add("new", 2, 10, tried)
        .run("");
    let levels: Vec<u32> = of(&twice, Kind::Place).iter().map(|p| p.level).collect();
    assert_eq!(levels, [2]);
}

#[test]
fn retire_over_the_unavailability_maximum() {
    for (quota, proposed) in [(4, false), (5, false), (6, true)] {
        let report = History::default()
            .add("a", 2, quota, QUOTA)
            .add("a", 2, 10 - quota, OK)
            .run("");
        assert_eq!(
            of(&report, Kind::Retire).len(),
            usize::from(proposed),
            "{quota}"
        );
    }
    // Too few started to say.
    let few = History::default().add("a", 2, 9, QUOTA).run("");
    assert!(of(&few, Kind::Retire).is_empty());
}

#[test]
fn retire_without_an_answer_in_the_week() {
    let gave_up = Shape {
        outcome: "gave-up",
        ..KO
    };
    let crash = Shape {
        outcome: "error",
        ..OPEN
    };
    for (n, proposed) in [(9, false), (10, true), (11, true)] {
        let report = History::default().add("a", 2, n, gave_up).run("");
        assert_eq!(
            of(&report, Kind::Retire).len(),
            usize::from(proposed),
            "{n}"
        );
    }
    for history in [
        History::default()
            .add("a", 2, 10, gave_up)
            .add("a", 2, 1, OK),
        History::default().add("a", 2, 10, Shape { at: OLD, ..gave_up }),
        History::default().add("a", 2, 10, crash),
    ] {
        assert!(of(&history.run(""), Kind::Retire).is_empty());
    }
}

#[test]
fn raise_the_load_of_a_level_that_waited_too_long() {
    // Out of quota at 10:00, the task starts again the next day.
    let run = |restart: &'static str| {
        let quota = Shape {
            at: "2026-12-20T10:00:00Z",
            ..QUOTA
        };
        let mut history = History::default();
        history
            .0
            .insert("q".into(), attempt("q", "T", "a", 2, quota));
        let next = Shape { at: restart, ..OK };
        history
            .0
            .insert("r".into(), attempt("r", "T", "b", 2, next));
        history.run("")
    };
    for (restart, proposed) in [
        ("2026-12-21T09:59:59Z", false),
        ("2026-12-21T10:00:00Z", false),
        ("2026-12-21T10:00:01Z", true),
    ] {
        let report = run(restart);
        assert_eq!(
            of(&report, Kind::RaiseLoad).len(),
            usize::from(proposed),
            "{restart}"
        );
    }
    let report = run("2026-12-21T22:00:00Z");
    let p = of(&report, Kind::RaiseLoad)[0];
    assert_eq!((p.level, &p.model), (2, &None));
    assert_eq!(p.attempts, ["q", "r"]);
    assert_eq!(p.figures["longest_wait_hours"], json!(36.0));
}

#[test]
fn the_figures_cover_eight_weeks_or_since() {
    let at = |at| Shape { at, ..KO };
    // Eight weeks before NOW is 2026-10-27T12:00:00Z.
    let history = History::default()
        .add("a", 2, 10, at("2026-10-27T11:59:59Z"))
        .add("b", 2, 10, at("2026-10-27T12:00:00Z"));
    let report = history.run("");
    let moved: Vec<_> = of(&report, Kind::MoveDown)
        .iter()
        .map(|p| p.model.clone().unwrap())
        .collect();
    assert_eq!(moved, ["p/b@1"]);
    let all = review(
        &matrix(""),
        &history.0,
        Some(stats::day("2026-10-01").unwrap()),
        NOW.parse().unwrap(),
    );
    assert_eq!(of(&all, Kind::MoveDown).len(), 2);
}

#[test]
fn a_move_that_empties_a_level_says_so() {
    let alone = History::default().add("c", 3, 10, KO).run("");
    assert_eq!(
        of(&alone, Kind::MoveDown)[0].change,
        "move from level 3 to level 2 (it is the only model of its level: add another one first)"
    );
    let one_stays = History::default()
        .add("a", 2, 10, KO)
        .add("b", 2, 10, OK)
        .run("");
    assert_eq!(
        of(&one_stays, Kind::MoveDown)[0].change,
        "move from level 2 to level 1"
    );
    let both_leave = History::default()
        .add("a", 2, 10, KO)
        .add("b", 2, 10, KO)
        .run("");
    let moves = of(&both_leave, Kind::MoveDown);
    assert_eq!(moves.len(), 2);
    for p in moves {
        assert_eq!(
            p.change,
            "move from level 2 to level 1 (with the others, this leaves level 2 without a model: \
             add one first)"
        );
    }
}
