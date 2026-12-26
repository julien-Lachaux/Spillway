//! Test support: an in-memory engine and the suite that every engine must pass.

pub mod conformance;
mod fake;

pub use fake::{FakeCall, FakeContainer, FakeEngine, FakeProgram, Op, FAKE_KIND};
