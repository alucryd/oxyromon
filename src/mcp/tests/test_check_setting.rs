use super::write::check_setting;

#[test]
fn test_check_setting() {
    // a value of each kind of setting, or none to unset it
    assert!(check_setting("ROM_DIRECTORY", Some("/roms")).is_ok());
    assert!(check_setting("PREFER_PARENTS", Some("true")).is_ok());
    assert!(check_setting("REGIONS_ALL", Some("EU,US")).is_ok());
    assert!(check_setting("DISCARD_FLAGS", None).is_ok());

    for (key, value, message) in [
        ("PREFER_PARENTS", None, "cannot be unset"),
        ("PREFER_PARENTS", Some("yes"), "takes \"true\" or \"false\""),
        ("PREFER_FORMAT", Some("RAR"), "is not a valid choice"),
        (
            "ZIP_COMPRESSION_LEVEL",
            Some("999"),
            "is outside the valid range",
        ),
        ("ZIP_COMPRESSION_LEVEL", Some("high"), "takes an integer"),
        ("NOT_A_SETTING", Some("1"), "unknown setting"),
    ] {
        let error = check_setting(key, value).unwrap_err();
        assert!(error.contains(message), "{key}: {error}");
    }
}
