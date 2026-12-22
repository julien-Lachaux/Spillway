use proptest::prelude::*;

use super::*;
use crate::AGENT_ROLES;

fn model(id: &str, access: &str, level: u32, lane: &str, private: bool) -> String {
    format!(
        "[[models]]\nid = \"{id}\"\nprovider = \"p\"\naccess = \"{access}\"\nlevel = {level}\n\
         lane = \"{lane}\"\nprivate_code = {private}\nvalidation = {}\n",
        level == 3
    )
}

/// Three levels; the third one needs validation.
fn matrix() -> Matrix {
    let mut text = "format = 1\n".to_string();
    for n in 1..=3 {
        text += &format!("[[levels]]\nnumber = {n}\nmeaning = \"m\"\n");
    }
    text += &model("one", "free", 1, "agent", false);
    text += &model("two-sub", "subscription", 2, "agent", true);
    text += &model("two-free", "free", 2, "agent", false);
    text += &model("top", "subscription", 3, "agent", true);
    text += &model("single-one", "free", 1, "single", true);
    text += "[projects.open]\nprivate = false\n\
             [projects.own]\ndefault_level_5 = true\n\
             [projects.closed]\nprivate = true\n";
    Matrix::parse(&text).unwrap()
}

fn request(level: u32, project: &str) -> PickRequest<'_> {
    PickRequest {
        level,
        lane: Lane::Agent,
        project,
        agent: None,
        approved_level: None,
        failures: 0,
        exclude: &[],
    }
}

fn id<'m>(result: Result<Pick<'m>, Refusal>) -> &'m str {
    &result.expect("a model").model.id
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn free_first_then_the_next_one_then_up_but_not_to_the_top() {
    let m = matrix();
    assert_eq!(id(m.pick(&request(2, "open"))), "two-free");
    let mut out = names(&["two-free"]);
    let r = PickRequest {
        exclude: &out,
        ..request(2, "open")
    };
    assert_eq!(id(m.pick(&r)), "two-sub");

    let one = names(&["one"]);
    let r = PickRequest {
        exclude: &one,
        ..request(1, "open")
    };
    let pick = m.pick(&r).unwrap();
    assert_eq!(pick.model.id, "two-free");
    assert_eq!(pick.picked_by, PickedBy::FallbackUp);

    out.push("two-sub".into());
    let r = PickRequest {
        exclude: &out,
        ..request(2, "open")
    };
    // "one" is free and available under the level: it is never given.
    assert_eq!(
        m.pick(&r),
        Err(Refusal::NoModel {
            from: 2,
            private: false
        })
    );
}

#[test]
fn a_project_is_private_unless_declared_public() {
    let m = matrix();
    for project in ["closed", "unlisted"] {
        let pick = m.pick(&request(1, project)).unwrap();
        assert_eq!(pick.model.id, "two-sub", "{project}");
        assert!(pick.private);
    }
    assert!(!m.project_is_private("open"));
    // Level 5 by default says nothing about the code being public.
    assert!(m.project_is_private("own"));
}

#[test]
fn level_5_needs_a_default_or_an_approval() {
    let m = matrix();
    let refused = Err(Refusal::ApprovalRequired { level: 3 });
    assert_eq!(m.pick(&request(3, "open")), refused);
    // An approval under the top level allows nothing there.
    let r = PickRequest {
        approved_level: Some(2),
        ..request(3, "open")
    };
    assert_eq!(m.pick(&r), refused);
    let r = PickRequest {
        approved_level: Some(3),
        ..request(3, "open")
    };
    assert_eq!(m.pick(&r).unwrap().level_5, Some(Level5::Approval));

    let pick = m.pick(&request(1, "own")).unwrap();
    assert_eq!(pick.model.id, "top");
    assert_eq!(pick.level_5, Some(Level5::ProjectDefault));
    let r = PickRequest {
        agent: Some("review-release"),
        ..request(1, "open")
    };
    assert_eq!(m.pick(&r).unwrap().level_5, Some(Level5::RoleDefault));
    let r = PickRequest {
        agent: Some("fixer"),
        ..request(3, "open")
    };
    assert_eq!(m.pick(&r), refused);
}

#[test]
fn failures_move_the_task_up_under_the_same_rules() {
    let m = matrix();
    let after = |failures, level, approved_level| PickRequest {
        failures,
        approved_level,
        ..request(level, "open")
    };
    assert_eq!(id(m.pick(&after(1, 1, None))), "one");
    let pick = m.pick(&after(2, 1, None)).unwrap();
    assert_eq!(pick.model.id, "two-free");
    assert_eq!(pick.picked_by, PickedBy::Escalation);
    assert_eq!(
        m.pick(&after(4, 1, None)),
        Err(Refusal::ApprovalRequired { level: 3 })
    );
    assert_eq!(id(m.pick(&after(4, 1, Some(3)))), "top");
}

#[test]
fn failures_never_move_a_task_above_the_top_level() {
    let m = matrix();
    for (failures, level, capped) in [(4, 1, false), (6, 1, true), (u32::MAX, 3, true)] {
        let request = PickRequest {
            failures,
            approved_level: Some(3),
            ..request(level, "open")
        };
        let pick = m.pick(&request).unwrap();
        assert_eq!((pick.model.id.as_str(), pick.capped), ("top", capped));
    }
    // A default project is at the top from the start: failures do not move it.
    let pick = m
        .pick(&PickRequest {
            failures: 2,
            ..request(1, "own")
        })
        .unwrap();
    assert_eq!((pick.model.level, pick.picked_by), (3, PickedBy::Matrix));
    let exclude = names(&["top"]);
    assert_eq!(
        m.pick(&PickRequest {
            failures: 9,
            exclude: &exclude,
            ..request(1, "own")
        }),
        Err(Refusal::NoModel {
            from: 3,
            private: true
        })
    );
}

#[test]
fn lanes_are_never_mixed_and_unknown_levels_are_refused() {
    let m = matrix();
    let single = |level| PickRequest {
        lane: Lane::Single,
        ..request(level, "open")
    };
    assert_eq!(id(m.pick(&single(1))), "single-one");
    assert_eq!(
        m.pick(&single(2)),
        Err(Refusal::NoModel {
            from: 2,
            private: false
        })
    );
    for level in [0, 4] {
        assert_eq!(
            m.pick(&request(level, "open")),
            Err(Refusal::UnknownLevel { top: 3 })
        );
    }
}

#[derive(Debug, Clone)]
struct Case {
    matrix: Matrix,
    level: u32,
    lane: Lane,
    project: &'static str,
    agent: Option<&'static str>,
    approved_level: Option<u32>,
    failures: u32,
    exclude: Vec<String>,
}

impl Case {
    fn request(&self) -> PickRequest<'_> {
        PickRequest {
            level: self.level,
            lane: self.lane,
            project: self.project,
            agent: self.agent,
            approved_level: self.approved_level,
            failures: self.failures,
            exclude: &self.exclude,
        }
    }

    fn authorised(&self) -> bool {
        self.matrix.project_is_level_5_by_default(self.project)
            || self
                .agent
                .is_some_and(|a| self.matrix.agent_is_level_5_by_default(a))
            || self
                .approved_level
                .is_some_and(|l| l >= self.matrix.top_level())
    }
}

fn case() -> impl Strategy<Value = Case> {
    let models = prop::collection::vec(
        (0u32..5, any::<bool>(), any::<bool>(), any::<bool>()),
        0..12,
    );
    let projects = prop::collection::vec((any::<bool>(), any::<bool>()), 2);
    let asked = (
        any::<u32>(),
        any::<bool>(),
        prop::sample::select(vec!["a", "b", "unlisted"]),
        prop::option::of(prop::sample::select(AGENT_ROLES.to_vec())),
        prop::option::of(1u32..6),
        0u32..12,
        prop::collection::vec(0usize..17, 0..6),
    );
    (1u32..=5, models, projects, asked).prop_map(|(top, models, projects, asked)| {
        let (level, single, project, agent, approved_level, failures, exclude) = asked;
        let mut text = "format = 1\n".to_string();
        for n in 1..=top {
            text += &format!("[[levels]]\nnumber = {n}\nmeaning = \"m\"\n");
        }
        // One per level in the agent lane, so that the matrix is accepted.
        let fixed = (0..top).map(|l| (l, false, l % 2 == 0, false));
        for (i, (level, free, private, single)) in fixed.chain(models).enumerate() {
            let level = level % top + 1;
            text += &format!(
                "[[models]]\nid = \"m{i}\"\nprovider = \"p\"\naccess = \"{}\"\nlevel = {level}\n\
                 lane = \"{}\"\nprivate_code = {private}\nvalidation = {}\n",
                if free { "free" } else { "subscription" },
                if single { "single" } else { "agent" },
                level == top
            );
        }
        for (name, (default, private)) in ["a", "b"].iter().zip(projects) {
            text +=
                &format!("[projects.{name}]\ndefault_level_5 = {default}\nprivate = {private}\n");
        }
        Case {
            matrix: Matrix::parse(&text).expect("a valid matrix"),
            level: level % top + 1,
            lane: if single { Lane::Single } else { Lane::Agent },
            project,
            agent,
            approved_level,
            failures,
            exclude: exclude.into_iter().map(|i| format!("m{i}")).collect(),
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn never_under_the_level_nor_the_top_without_a_right(case in case()) {
        if let Ok(pick) = case.matrix.pick(&case.request()) {
            let model = pick.model;
            let steps = case.failures / case.matrix.parameters.max_failures as u32;
            prop_assert!(model.level >= (case.level + steps).min(case.matrix.top_level()));
            prop_assert_eq!(model.lane, case.lane);
            prop_assert!(!case.exclude.contains(&model.id));
            prop_assert!(model.level < case.matrix.top_level() || case.authorised());
            prop_assert_eq!(pick.level_5.is_some(), model.level == case.matrix.top_level());
            prop_assert!(model.private_code || !case.matrix.project_is_private(case.project));
        }
    }

    #[test]
    fn same_inputs_same_output(case in case()) {
        let again = case.clone();
        prop_assert_eq!(case.matrix.pick(&case.request()), again.matrix.pick(&again.request()));
    }

    /// Excluding one more model never yields a model that comes earlier in the order.
    #[test]
    fn exclusions_only_move_forward(case in case()) {
        if let Ok(first) = case.matrix.pick(&case.request()) {
            let mut more = case.clone();
            more.exclude.push(first.model.id.clone());
            if let Ok(next) = more.matrix.pick(&more.request()) {
                prop_assert!(next.model.level >= first.model.level);
                if next.model.level == first.model.level {
                    prop_assert!(next.model.access >= first.model.access);
                }
            }
        }
    }
}
