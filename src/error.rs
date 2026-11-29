use std::{
    error::Error,
    fmt::{self, Display, Formatter},
};
#[derive(Debug)]
pub enum LkeError {
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    Seed(crate::seed::SeedError),
    Json(serde_json::Error),
    Input(String),
    Integrity(String),
    Conflict(String),
    Entropy(String),
    NotFound(String),
    Quota(String),
    Forbidden(String),
}
impl Display for LkeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O: {e}"),
            Self::Sqlite(e) => write!(f, "database: {e}"),
            Self::Seed(e) => Display::fmt(e, f),
            Self::Json(e) => write!(f, "JSON: {e}"),
            Self::Input(e) => write!(f, "invalid input: {e}"),
            Self::Integrity(e) => write!(f, "integrity: {e}"),
            Self::Conflict(e) => write!(f, "conflict: {e}"),
            Self::Entropy(e) => write!(f, "entropy: {e}"),
            Self::NotFound(e) => write!(f, "not found: {e}"),
            Self::Quota(e) => write!(f, "quota exceeded: {e}"),
            Self::Forbidden(e) => write!(f, "forbidden: {e}"),
        }
    }
}
impl Error for LkeError {}
impl From<std::io::Error> for LkeError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<rusqlite::Error> for LkeError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}
impl From<serde_json::Error> for LkeError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}
impl From<crate::seed::SeedError> for LkeError {
    fn from(e: crate::seed::SeedError) -> Self {
        Self::Seed(e)
    }
}
