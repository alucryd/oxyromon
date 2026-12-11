use super::*;

#[test]
fn test_safe_filename() {
    assert_eq!(safe_filename("Test Game (USA).zip"), "Test Game (USA).zip");
    // A client-chosen name is joined onto a directory, so it may not climb out.
    assert_eq!(safe_filename("../../etc/passwd"), "passwd");
    assert_eq!(safe_filename("..\\..\\windows\\system32"), "system32");
    assert_eq!(safe_filename("../.."), "download");
    assert_eq!(safe_filename(""), "download");
}
