use super::*;

#[test]
fn test() {
    assert!(is_gdi_name("disc.gdi"));
    assert!(is_gdi_name("DISC.GDI"));
    assert!(!is_gdi_name("disc.cue"));
    assert!(!is_gdi_name("gdi"));
    assert!(!is_gdi_name(".gdi"));
}
