//! Wii U disc builders. Keys are local to the build and never part of a recipe.
pub mod v1;

use crate::wiiu::error::Error as DiscError;

impl From<DiscError> for crate::Error {
    fn from(error: DiscError) -> Self {
        match error {
            DiscError::Io(e) => Self::Io(e),
            DiscError::BadMagic { expected, found } => Self::BadMagic { expected, found },
            DiscError::Unsupported(e) => Self::Unsupported(e),
            DiscError::Corrupt(e) => Self::Corrupt(e),
            DiscError::MissingKey(e) => Self::WrongSource(format!("missing key: {e}")),
        }
    }
}

/// Read disc and common keys from Cemu's keys.txt or a Wii U's otp.bin.
pub fn load_keys(path: &std::path::Path) -> crate::Result<Vec<[u8; 16]>> {
    Ok(crate::wiiu::keys::load_keys(path)?)
}
