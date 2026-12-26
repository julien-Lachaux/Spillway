use std::fmt;

#[derive(Debug)]
pub enum Error {
    /// The database file or its folder cannot be used.
    File(String),
    /// SQLite failed: a damaged database, a full disk, a lock held too long.
    Database(rusqlite::Error),
    /// The database was written by a newer Spillway, or is not ours. It was not touched.
    Foreign(String),
    /// An argument or an answer of an environment that is not accepted.
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(why) | Self::Foreign(why) | Self::Invalid(why) => f.write_str(why),
            Self::Database(e) => write!(f, "database: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self::Database(e)
    }
}
