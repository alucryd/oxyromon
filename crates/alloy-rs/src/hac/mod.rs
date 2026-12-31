//! Switch builders. Keys are local to the build and never part of a recipe.
pub mod v1;

use std::path::Path;

use crate::switch::error::Error as SwitchError;
pub use crate::switch::keys::Keys;

impl From<SwitchError> for crate::Error {
    fn from(error: SwitchError) -> Self {
        match error {
            SwitchError::Io(e) => Self::Io(e),
            SwitchError::BadMagic { expected, found } => Self::BadMagic { expected, found },
            SwitchError::Unsupported(e) => Self::Unsupported(e),
            SwitchError::MissingKey(e) => Self::WrongSource(format!("missing key: {e}")),
            SwitchError::InvalidKey(e) => Self::WrongSource(format!("invalid key: {e}")),
            SwitchError::Hex(e) => Self::WrongSource(format!("invalid key: {e}")),
            SwitchError::Corrupt(e)
            | SwitchError::Verification(e)
            | SwitchError::Compression(e) => Self::Corrupt(e),
        }
    }
}

/// Read a prod.keys, and the title keys in it, if any. The console's own
/// keys are checked against their known checksums, and come from `fallback`
/// when `path` holds title keys alone.
pub fn load_keys(path: &Path, fallback: Option<&Path>) -> crate::Result<Keys> {
    let mut keys = match (Keys::load(path, true), fallback) {
        (Err(SwitchError::MissingKey(_)), Some(fallback)) => Keys::load(fallback, true)?,
        (result, _) => result?,
    };
    keys.load_title_keys(path)?;
    Ok(keys)
}
