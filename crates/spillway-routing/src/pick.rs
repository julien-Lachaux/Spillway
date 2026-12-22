//! The pick of a model for one task: the "Rules of the pick" of `spec-model-routing.md`.
//! Pure: the same matrix and request always give the same answer. Whether an approval is
//! recorded is the caller's to verify.

use crate::{Lane, Matrix, Model};

/// What is asked. Every value was validated by the caller.
#[derive(Debug, Clone, Copy)]
pub struct PickRequest<'a> {
    /// The level of the brief.
    pub level: u32,
    pub lane: Lane,
    pub project: &'a str,
    pub agent: Option<&'a str>,
    /// The level of the approval recorded for this task, if one was verified.
    pub approved_level: Option<u32>,
    /// Failed attempts of the task so far (red tests or a refused review).
    pub failures: u32,
    /// Models out of quota, unreachable or already failed on this task.
    pub exclude: &'a [String],
}

/// Why the top level may be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level5 {
    ProjectDefault,
    RoleDefault,
    Approval,
}

/// How the model was reached, in the words of `spillway-log start --picked-by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickedBy {
    Matrix,
    Escalation,
    FallbackUp,
}

impl PickedBy {
    pub fn word(self) -> &'static str {
        match self {
            PickedBy::Matrix => "matrix",
            PickedBy::Escalation => "escalation",
            PickedBy::FallbackUp => "fallback-up",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick<'m> {
    pub model: &'m Model,
    pub picked_by: PickedBy,
    /// Set when the model is of the top level: what allows it.
    pub level_5: Option<Level5>,
    /// Only models allowed for private code were considered.
    pub private: bool,
    /// The failures would move the task above the highest level: it stays there.
    pub capped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The matrix does not declare the level asked.
    UnknownLevel { top: u32 },
    /// The task is at the top level and nothing allows it there.
    ApprovalRequired { level: u32 },
    /// Nothing left from the level `from` up: the task waits.
    NoModel { from: u32, private: bool },
}

impl Matrix {
    /// Never a model under the level of the task, and never one of the top level without a
    /// default or an approval.
    pub fn pick(&self, request: &PickRequest) -> Result<Pick<'_>, Refusal> {
        let top = self.top_level();
        if request.level < 1 || request.level > top {
            return Err(Refusal::UnknownLevel { top });
        }
        let default = if self.project_is_level_5_by_default(request.project) {
            Some(Level5::ProjectDefault)
        } else if request
            .agent
            .is_some_and(|a| self.agent_is_level_5_by_default(a))
        {
            Some(Level5::RoleDefault)
        } else {
            None
        };
        let level_5 = default.or_else(|| {
            request
                .approved_level
                .is_some_and(|level| level >= top)
                .then_some(Level5::Approval)
        });
        // A project or a role at the top level by default has all its tasks there.
        let base = if default.is_some() {
            top
        } else {
            request.level
        };
        let steps = request.failures / self.parameters.max_failures.max(1) as u32;
        let asked = base.saturating_add(steps);
        // There is nothing above the highest level.
        let from = asked.min(top);
        if from >= top && level_5.is_none() {
            return Err(Refusal::ApprovalRequired { level: top });
        }
        let private = self.project_is_private(request.project);
        let ceiling = if level_5.is_some() { top } else { top - 1 };
        for level in from..=ceiling {
            let found = self
                .models_at(level, request.lane)
                .into_iter()
                .find(|m| (!private || m.private_code) && !request.exclude.contains(&m.id));
            if let Some(model) = found {
                return Ok(Pick {
                    model,
                    picked_by: if level > from {
                        PickedBy::FallbackUp
                    } else if from > base {
                        PickedBy::Escalation
                    } else {
                        PickedBy::Matrix
                    },
                    level_5: level_5.filter(|_| level == top),
                    private,
                    capped: asked > top,
                });
            }
        }
        Err(Refusal::NoModel { from, private })
    }
}

#[cfg(test)]
mod tests;
