//! The parts of the `spillway` client that the desktop application shares with the command line:
//! the list of environments, the calls to them, the link to GitHub and the deployments. The
//! command lines themselves stay in the binary.

pub mod client;
pub mod deploy;
pub mod enroll;
pub mod environments;
pub mod failure;
pub mod github;
pub mod moving;
pub mod transport;
