//! The commands of the desktop interface (`specs/spec-ui-data.md`): one per method of the view's
//! `DataClient`. [`App::dispatch`] runs a command by its name; the Tauri shell only forwards to
//! it. A call blocks while environments are asked, so the shell runs it off its main thread.

mod actions;
mod app;
mod approvals;
mod assigning;
mod briefs;
mod dispatch;
mod documentation;
mod error;
mod errors;
mod fleet;
mod github_repository;
mod github_rules;
mod groups;
mod mode;
mod news;
mod open;
mod providers;
mod publication;
mod reads;
mod reviews;
mod rules;
mod serving;
mod settings;
mod setup;
mod snapshots;
mod trust;
mod watch;
mod workflows;

pub use app::App;
pub use dispatch::{COMMANDS, SHELL_COMMANDS};
pub use error::CommandError;
pub use fleet::{Fleet, Member, SshFleet};
pub use open::follow_link;
pub use spillway::client::Problem;
pub use spillway::operator::{answer_ssh, Key, Refused, Unlock};
pub use spillway::transport::Program;
pub use spillway_ui_data::{Alert, Notifications};
pub use watch::Watched;
