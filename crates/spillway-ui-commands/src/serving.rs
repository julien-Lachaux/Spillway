//! The orchestrator of this workstation, for as long as the application runs. It is not a service:
//! nothing may work here unattended (operator decision, 2026-12-26). It ends with the application,
//! even one that is killed: it stops when the pipe the application holds is closed.

use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use spillway::client::Problem;
use spillway::environments::LOCAL;
use spillway::transport::Program;
use spillway_common::envelope::ErrorCode;
use spillway_common::environment::Role;
use spillway_orchestrator::task::{State, Task};

use crate::app::{lock, App};
use crate::{CommandError, Fleet};

/// How long it may take to answer once started, then to end once told to.
const PATIENCE: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(50);

/// The process this application started.
pub(crate) struct Serving(Child);

impl Serving {
    fn runs(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }

    /// Closing its input ends it; one that does not listen is killed.
    fn end(mut self) {
        drop(self.0.stdin.take());
        let limit = Instant::now() + PATIENCE;
        while self.runs() && Instant::now() < limit {
            thread::sleep(LOOK);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl<F: Fleet> App<F> {
    /// Whether the orchestrator of the workstation is the one this application started.
    pub(crate) fn serves(&self) -> bool {
        // A start may be downloading: what reads the orchestrators does not wait for it.
        let mut serving = match self.serving.try_lock() {
            Ok(serving) => serving,
            Err(TryLockError::Poisoned(serving)) => serving.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        serving.as_mut().is_some_and(Serving::runs)
    }

    /// Starts it, after downloading its program when it is not there. One that runs already is left as
    /// it is.
    pub(crate) fn orchestrator_start(&self) -> Result<(), CommandError> {
        self.usable(LOCAL)?;
        // Held to the end: two presses must not start two.
        let mut serving = lock(&self.serving);
        let program = if self.has_orchestrator() {
            Ok(())
        } else {
            self.take_role()
        };
        let done = program
            .and_then(|()| self.usable_orchestrator(LOCAL))
            .and_then(|()| {
                if self.is_serving()? {
                    return Ok(());
                }
                if let Some(old) = serving.take() {
                    old.end();
                }
                *serving = Some(self.serve()?);
                Ok(())
            });
        self.changed();
        done
    }

    /// Stops the one this application started, and no other.
    pub(crate) fn orchestrator_stop(&self) -> Result<(), CommandError> {
        let mut serving = lock(&self.serving);
        if let Some(own) = serving.take() {
            own.end();
        }
        self.changed();
        if self.is_serving()? {
            return Err(CommandError::new(
                "orchestrator_not_ours",
                "it was not started by this application: stop it where it was started",
            ));
        }
        Ok(())
    }

    /// The tasks whose agent works on this workstation and would go on alone once the application
    /// has quit. None while an orchestrator started elsewhere looks after them. What cannot be read
    /// does not hold the application.
    pub fn left_alone(&self) -> Vec<String> {
        if self.is_serving().unwrap_or(false) && !self.serves() {
            return Vec::new();
        }
        let at_work = self.at_work_here().unwrap_or_default().into_iter();
        at_work.map(|task| task.title).collect()
    }

    /// Stops the orchestrator, then these agents: their tasks go on at its next start.
    pub fn stop_agents(&self) -> Result<(), CommandError> {
        // First, or it would give out the next task.
        self.orchestrator_stop()?;
        for task in self.at_work_here()? {
            let slug = Map::from_iter([("slug".to_string(), json!(task.workspace))]);
            self.fleet.call(LOCAL, Program::Env, "agent.stop", slug)?;
        }
        self.changed();
        Ok(())
    }

    /// The tasks with a session on this workstation, an author or a reviewer, as its environment
    /// says: a state may have been written long ago.
    fn at_work_here(&self) -> Result<Vec<Task>, CommandError> {
        let (tasks, _) = self.tasks_of(LOCAL).ok_or_else(CommandError::answer)?;
        let runs = |task: &Task| {
            let reviewed = task.review.as_ref().is_some_and(|r| r.state == "running");
            let Some(slug) = &task.workspace else {
                return false;
            };
            if task.environment != LOCAL || (task.state != State::Running && !reviewed) {
                return false;
            }
            let slug = Map::from_iter([("slug".to_string(), json!(slug))]);
            match self.fleet.call(LOCAL, Program::Env, "agent.show", slug) {
                Ok(session) => session["state"] == json!("running"),
                Err(Problem::Refused(e)) => e.code != ErrorCode::UnknownWorkspace,
                Err(_) => true,
            }
        };
        let tasks = tasks.into_iter().map(|tracked| tracked.task);
        Ok(tasks.filter(runs).collect())
    }

    /// The role brings its program: `spillway-env` downloads the one of the release.
    fn take_role(&self) -> Result<(), CommandError> {
        let info = self
            .fleet
            .call(LOCAL, Program::Env, "environment.info", Map::new())?;
        let wanted = Role::Orchestrator.as_str();
        // `sensei` is what the workstation is: it is kept without being asked.
        let mut roles: Vec<String> = info["roles"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|role| ![wanted, Role::Sensei.as_str()].contains(role))
            .map(String::from)
            .collect();
        roles.push(wanted.into());
        self.environment_roles(LOCAL, &roles).map(|_| ())
    }

    fn is_serving(&self) -> Result<bool, CommandError> {
        let status = self
            .fleet
            .call(LOCAL, Program::Orchestrator, "status", Map::new())?;
        Ok(status["state"] == json!("running"))
    }

    /// Until it says that it runs, so that the project can be given to it at once.
    fn serve(&self) -> Result<Serving, CommandError> {
        let failed = |why: &str| CommandError::new("orchestrator_failed", why);
        let mut child = self
            .fleet
            .orchestrator()
            .map_err(|why| failed(&why))?
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| failed(&e.to_string()))?;
        // Read to the end: a full pipe would stop it.
        let said = Arc::new(Mutex::new(String::new()));
        let reader = child.stderr.take().map(|errors| {
            let said = said.clone();
            thread::spawn(move || {
                let lines = BufReader::new(errors).split(b'\n').map_while(Result::ok);
                for line in lines {
                    *lock(&said) = String::from_utf8_lossy(&line).chars().take(500).collect();
                }
            })
        });
        let mut serving = Serving(child);
        let limit = Instant::now() + PATIENCE;
        while Instant::now() < limit {
            if !serving.runs() {
                if let Some(reader) = reader {
                    let _ = reader.join();
                }
                return Err(failed(&lock(&said)));
            }
            if self.is_serving().unwrap_or(false) {
                return Ok(serving);
            }
            thread::sleep(LOOK);
        }
        serving.end();
        Err(failed("it started but does not answer"))
    }
}
