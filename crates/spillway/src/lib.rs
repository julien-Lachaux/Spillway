//! The parts of the `spillway` client that the desktop application shares with the command line:
//! the list of environments, the calls to them, the link to GitHub and the deployments. The
//! command lines themselves stay in the binary.

#[cfg(any(target_os = "linux", windows))]
mod askpass;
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
pub mod mode;
pub mod moving;
pub mod operator;
pub mod programs;
pub mod release;
pub mod transport;
pub mod versions;
