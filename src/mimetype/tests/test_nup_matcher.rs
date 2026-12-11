use super::*;

#[test]
fn test_valid() {
    assert!(nup_matcher(&[0x4E, 0x55, 0x50, 0x01]));
}

#[test]
fn test_other_major_version() {
    assert!(!nup_matcher(&[0x4E, 0x55, 0x50, 0x02]));
}

#[test]
fn test_too_short() {
    assert!(!nup_matcher(&[0x4E, 0x55, 0x50]));
}
