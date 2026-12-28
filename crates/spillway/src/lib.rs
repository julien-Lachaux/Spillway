//! The parts of the `spillway` client that the desktop application shares with the command line:
//! the list of environments, the calls to them, the link to GitHub and the deployments. The
//! command lines themselves stay in the binary.

pub mod agents;
mod askpass;
pub mod brief;
pub mod checks;
pub mod client;
// Used on Windows; its rules are tested everywhere.
#[cfg(any(windows, test))]
mod credential;
pub mod deploy;
pub mod enroll;
pub mod environments;
pub mod failure;
pub mod github;
pub mod github_app;
mod identity;
pub mod mode;
pub mod moving;
pub mod operator;
pub mod own_key;
pub mod programs;
pub mod proposal;
pub mod publish;
pub mod release;
pub mod said;
pub mod transport;
pub mod versions;
