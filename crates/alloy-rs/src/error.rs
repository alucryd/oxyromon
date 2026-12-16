//! Crate-wide error type.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("bad magic: expected {expected}, found {found}")]
    BadMagic { expected: String, found: String },

    #[error("unsupported format: {0}")]
    Unsupported(String),

    #[error("corrupt data: {0}")]
    Corrupt(String),

    #[error("wrong source: {0}")]
    WrongSource(String),

    /// A recipe that does not parse, or asks for what its inputs can't give.
    #[error("bad recipe: {0}")]
    Recipe(String),
}

pub type Result<T> = std::result::Result<T, Error>;
