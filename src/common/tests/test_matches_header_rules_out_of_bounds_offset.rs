use super::*;

#[test]
fn test() {
    let mut buffer = [0u8; 32];
    buffer[..4].copy_from_slice(b"NES\x1a");

    let rule = |start_byte: i64, hex_value: &str| Rule {
        id: 0,
        start_byte,
        hex_value: hex_value.to_owned(),
        header_id: 0,
    };

    assert!(!matches_header_rules(&buffer[..16], 16, &[rule(16, "00")]));
    assert!(!matches_header_rules(&buffer, 16, &[rule(16, "00")]));
    assert!(!matches_header_rules(&buffer[..16], 16, &[rule(100, "00")]));
    assert!(!matches_header_rules(&buffer[..16], 16, &[rule(-1, "4E")]));
}
