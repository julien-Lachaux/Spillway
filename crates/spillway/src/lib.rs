//! The parts of the `spillway` client that the desktop application shares with the command line:
//! the list of environments and the calls to them. The commands themselves stay in the binary.

pub mod client;
pub mod environments;
pub mod moving;
pub mod transport;
