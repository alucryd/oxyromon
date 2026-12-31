//! Wii disc builders. Keys are local to the build and never part of a recipe.
pub mod v1;

/// Read Wii common keys from a text file, BootMii backup or OTP.
pub fn load_keys(path: &std::path::Path) -> crate::Result<Vec<[u8; 16]>> {
    crate::gcwii::keys::load_keys(path).map_err(|error| match error {
        crate::gcwii::error::Error::Io(e) => crate::Error::Io(e),
        e => crate::Error::Corrupt(e.to_string()),
    })
}
