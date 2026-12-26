use serde::Serialize;
use spillway::client::Problem;
use spillway::operator::Refused;
use spillway_routing::plain;

/// Why a command failed, as the view receives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    /// A code of the contract, or one of the client's own.
    pub code: String,
    pub message: String,
    /// What the operator must act on: a program, an account, a repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

impl CommandError {
    /// The message may hold text from an environment: it is cleaned.
    pub fn new(code: &str, message: impl AsRef<str>) -> Self {
        Self {
            code: code.into(),
            message: plain(message.as_ref()),
            subject: None,
        }
    }

    /// An answer that does not follow the contract.
    pub(crate) fn answer() -> Self {
        Self::new(
            "unreachable",
            "the answer of the environment does not follow the contract",
        )
    }
}

impl From<Problem> for CommandError {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Unreachable(silence) => Self::new(silence.code, silence.why),
            Problem::Incompatible(why) => Self::new("incompatible_contract", why),
            Problem::Refused(error) => Self::new(error.code.as_str(), &error.message),
        }
    }
}

impl From<Refused> for CommandError {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Passphrase => Self::new(
                "passphrase_refused",
                "this passphrase does not open the operator key",
            ),
            Refused::Key(why) => Self::new("operator_key", why),
            Refused::Problem(problem) => problem.into(),
        }
    }
}

impl From<spillway_ui_data::Error> for CommandError {
    fn from(error: spillway_ui_data::Error) -> Self {
        Self::new("local_data", error.to_string())
    }
}
