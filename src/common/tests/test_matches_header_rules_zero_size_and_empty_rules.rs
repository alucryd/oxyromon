use super::*;

#[test]
fn test() {
    let mut buffer = [0u8; 16];
    buffer[..4].copy_from_slice(b"NES\x1a");
    let rules = [Rule {
        id: 0,
        start_byte: 0,
        hex_value: "4E45531A".to_owned(),
        header_id: 0,
    }];

    assert!(!matches_header_rules(&buffer, 0, &rules));
    assert!(!matches_header_rules(&buffer, 0, &[]));
    assert!(matches_header_rules(&buffer, 16, &[]));
    assert!(!matches_header_rules(&buffer[..10], 16, &[]));
}
