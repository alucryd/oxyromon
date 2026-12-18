use super::*;
use std::path::Path;

#[test]
fn test() {
    assert!(is_recipe(Path::new("Game (Europe).toml")));
    assert!(is_recipe(Path::new("Game (Europe).toml2")));
    assert!(is_recipe(Path::new("Game (Europe).TOML1")));
    assert!(!is_recipe(Path::new("Game (Europe).bps")));
    assert!(!is_recipe(Path::new("Game (Europe).tomlx")));
    assert!(!is_recipe(Path::new("Game (Europe)")));
}

/// A directory whose name is not UTF-8, which Unix allows: its recipes
/// are still recipes, their extension is.
#[cfg(unix)]
#[test]
fn non_utf8_directory() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    assert!(is_recipe(Path::new(OsStr::from_bytes(
        b"/games/\xFF/Game (Europe).toml1"
    ))));
}
