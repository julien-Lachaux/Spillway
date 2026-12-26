//! What the shell asks on its own, while nobody looks at the window: what to tell the system, and
//! what the icon of the notification area says.

use spillway_orchestrator::task::State;
use spillway_ui_data::{alerts, Alert, Kind, Notifications, Told};

use crate::app::{lock, now, App};
use crate::{settings, CommandError, Fleet};

/// Kept under the workstation, which is never removed.
const PLACE: &str = "local";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    /// To be told to the system now; none is given twice.
    pub alerts: Vec<Alert>,
    /// Tasks at work.
    pub running: usize,
    /// What still needs the operator.
    pub waiting: usize,
}

impl<F: Fleet> App<F> {
    /// What the operator chose about the alerts, the icon and the background.
    pub fn notifications(&self) -> Result<Notifications, CommandError> {
        Ok(settings::load(&self.config)?.notifications)
    }

    /// Read the environments and say what is new. It blocks while they are asked.
    pub fn watch(&self, paused: bool) -> Result<Watched, CommandError> {
        let on = self.notifications()?;
        let issues = self.attention()?;
        let notices = self.notices()?.items;
        let tasks = self.tracked()?;
        let running = tasks
            .items
            .iter()
            .filter(|t| t.task.state == State::Running)
            .count();
        let store = lock(&self.store);
        let told = store.state::<Told>(PLACE, Kind::Told)?.map(|s| s.value);
        let (known, alerts) = alerts(&on, paused, &issues, &notices, told.clone(), now());
        // Written before anything is told: a failure to write must not repeat an alert for ever.
        if told.as_ref() != Some(&known) {
            store.save_state(PLACE, Kind::Told, now(), &known)?;
        }
        Ok(Watched {
            alerts,
            running,
            waiting: issues.len(),
        })
    }
}
