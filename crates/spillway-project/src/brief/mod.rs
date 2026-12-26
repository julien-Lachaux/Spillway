//! The guided creation of a definition (`specs/spec-project-brief.md`): the prompt for a model,
//! generated from the schema, and the way back from its JSON answer to TOML. Text in, text out: no
//! file, no network, and no model is ever called.

mod answer;
mod prompt;
mod settle;
#[cfg(test)]
mod tests;
mod toml;

pub use answer::{correction, read_answer};
pub use prompt::prompt;
pub use settle::{
    commands, identify, points, read_draft, secrets_in, secrets_in_answer, settle, with_answers,
    Kind, Point, Refused, Settled, Why,
};
pub use toml::to_toml;

/// The person's own prompt, relative to the project root.
pub const STARTING_PROMPT_PATH: &str = ".spillway/starting-prompt.md";
