use super::*;

#[test]
fn test() {
    let mut buffer = [0u8; 128];
    buffer[1..10].copy_from_slice(b"ATARI7800");
    buffer[100..106].copy_from_slice(b"ACTUAL");
    let rules = [
        Rule {
            id: 0,
            start_byte: 1,
            hex_value: "415441524937383030".to_owned(),
            header_id: 0,
        },
        Rule {
            id: 0,
            start_byte: 100,
            hex_value: "41435455414c".to_owned(),
            header_id: 0,
        },
    ];

    assert!(matches_header_rules(&buffer, 128, &rules));

    buffer[105] = b'X';
    assert!(!matches_header_rules(&buffer, 128, &rules));
}
