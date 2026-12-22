//! The guided creation of a definition (`specs/spec-project-brief.md`): the prompt for a model,
//! generated from the schema, and the way back from its JSON answer to TOML. Text in, text out: no
//! file, no network, and no model is ever called.

mod answer;
mod prompt;
#[cfg(test)]
mod tests;
mod toml;

pub use answer::{correction, read_answer};
pub use prompt::prompt;
pub use toml::to_toml;
