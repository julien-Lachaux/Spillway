//! The attempt journal as a library: reading journals, rebuilding the attempts and computing the
//! follow-up table, for the `spillway-log` binary and for the crates that review its figures.

pub mod event;
pub mod fields;
pub mod journal;
pub mod stats;
pub mod view;
