//! The model matrix of `spec-model-routing.md`: the format of `routing.toml`, what
//! `routing check` refuses, and the order of the models inside a level.
//!
//! The matrix is the operator's data. Nothing here names a model or a provider, and nothing
//! here writes the file.

mod file;
mod matrix;
mod problem;

pub use file::{default_path, load, LoadError, MAX_BYTES};
pub use matrix::{Access, Lane, Level, Matrix, Model, Parameters, AGENT_ROLES};
pub use problem::{plain, Problem};
