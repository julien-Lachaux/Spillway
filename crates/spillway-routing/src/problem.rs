//! One thing wrong in a matrix file, and the escaping of what is printed.

/// Values come from a file and must not drive the terminal or forge a line of the output.
pub use spillway_common::text::plain;

/// What is wrong, and where when the line is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: Option<usize>,
    pub message: String,
}

impl Problem {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: plain(&message.into()),
        }
    }
}
