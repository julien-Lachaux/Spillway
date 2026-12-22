//! The model matrix of `spec-model-routing.md`: the format of `routing.toml`, what
//! `routing check` refuses, the order of the models inside a level, and the pick of a model.
//!
//! The matrix is the operator's data. Nothing here names a model or a provider, and nothing
//! here writes the file.

mod file;
mod matrix;
mod pick;
mod problem;

pub use file::{default_path, load, LoadError, MAX_BYTES};
pub use matrix::{is_project_id, Access, Lane, Level, Matrix, Model, Parameters, AGENT_ROLES};
pub use pick::{Level5, Pick, PickRequest, PickedBy, Refusal};
pub use problem::{plain, Problem};
