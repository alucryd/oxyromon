use super::*;

#[test]
fn plain_names_are_safe() {
    assert!(is_safe_relative_name("Test Game (USA, Europe)"));
    assert!(is_safe_relative_name("Test Game (USA, Europe).rom"));
    // a dot inside a name is part of it, not a component
    assert!(is_safe_relative_name(".hack//G.U. Plus Vol.1"));
}

#[test]
fn subfolders_are_safe() {
    // how an IRD describes a file inside the JB folder
    assert!(is_safe_relative_name("PS3_GAME/USRDIR/EBOOT.BIN"));
    assert!(is_safe_relative_name("PS3_UPDATE/PS3UPDAT.PUP"));
    // a Windows separator subfolder is contained as well, on either platform
    assert!(is_safe_relative_name("PS3_GAME\\USRDIR\\EBOOT.BIN"));
}

#[test]
fn traversal_is_refused() {
    assert!(!is_safe_relative_name(".."));
    assert!(!is_safe_relative_name("../x"));
    assert!(!is_safe_relative_name("a/../b"));
    assert!(!is_safe_relative_name("a/.."));
    assert!(!is_safe_relative_name("PS3_GAME/../../x"));
}

#[test]
fn current_directory_is_refused() {
    assert!(!is_safe_relative_name("."));
    assert!(!is_safe_relative_name("./x"));
    assert!(!is_safe_relative_name("a/./b"));
}

#[test]
fn absolute_names_are_refused() {
    assert!(!is_safe_relative_name("/abs"));
    assert!(!is_safe_relative_name("/"));
}

#[test]
fn empty_names_are_refused() {
    assert!(!is_safe_relative_name(""));
}

#[test]
fn windows_separators_are_refused() {
    // DATs come from Windows tools: a backslash is a separator too
    assert!(!is_safe_relative_name("..\\x"));
    assert!(!is_safe_relative_name("PS3_GAME\\..\\..\\x"));
    assert!(!is_safe_relative_name("\\abs"));
    assert!(!is_safe_relative_name("a\\b\\..\\c"));
    // a drive prefix, which only Path itself recognizes as one on Windows,
    // is at least never an empty or dotted part
    assert!(!is_safe_relative_name("C:\\"));
}

#[test]
fn windows_trimmed_traversal_is_refused() {
    // Windows trims trailing dots and spaces before resolving `..`
    assert!(!is_safe_relative_name(".. /.. /evil.bin"));
    assert!(!is_safe_relative_name("PS3_GAME/.. /evil.bin"));
    assert!(!is_safe_relative_name("a\\.. .\\b"));
    assert!(!is_safe_relative_name("... /x"));
    assert!(!is_safe_relative_name(". /x"));
}
