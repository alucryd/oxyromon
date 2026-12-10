use super::*;

#[test]
fn test_url_filename() {
    assert_eq!(
        url_filename("http://example.com/Test%20Game%20(USA).zip"),
        "Test Game (USA).zip"
    );
    assert_eq!(url_filename("http://example.com/rom.zip"), "rom.zip");
    // Query strings and fragments are not part of the name.
    assert_eq!(
        url_filename("http://example.com/rom.zip?token=abc#frag"),
        "rom.zip"
    );
    // Nothing usable to name it after.
    assert_eq!(url_filename("http://example.com/"), "download");
    // Decoding must not be able to climb out of the directory it is joined onto.
    assert_eq!(
        url_filename("http://example.com/%2E%2E%2F%2E%2E%2Fetc%2Fpasswd"),
        "passwd"
    );
    assert_eq!(url_filename("http://example.com/%2E%2E%2F"), "download");
}
