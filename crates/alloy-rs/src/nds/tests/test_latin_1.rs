use super::*;

#[test]
fn names_past_ascii_read_as_latin_1() {
    assert_eq!(name(&[0x82, 0x91, b'a']).unwrap(), "\u{82}\u{91}a");
    assert_eq!(name_bytes("\u{82}\u{91}a").unwrap(), [0x82, 0x91, b'a']);
    assert!(name_bytes("\u{3042}").is_err());
    assert!(name_bytes("a\0b").is_err());
    assert!(name(b"..").is_err());
}
