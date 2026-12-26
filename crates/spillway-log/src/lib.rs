//! The attempt journal as a library: reading journals, rebuilding the attempts and computing the
//! follow-up table, for the `spillway-log` binary; and the rules of the weekly review, for
//! `spillway routing review`. And the journal of `spillway-env` calls.

pub mod calls;
pub mod event;
pub mod fields;
pub mod journal;
pub mod review;
pub mod stats;
pub mod view;
