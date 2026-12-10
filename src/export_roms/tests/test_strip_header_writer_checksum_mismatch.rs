use super::strip_header_support::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let dir = &env.tmp_directory;
    let destination = dir.join("dest.nes");
    std::fs::write(&destination, b"existing").unwrap();

    let header = make_header(16);
    let rules = [make_rule(0, "4E4553")];

    // CRC mismatch fails first and preserves destination
    let tampered_source = dir.join("tampered.nes");
    let mut tampered_payload = payload_bytes();
    tampered_payload[0] ^= 0xFF;
    let mut tampered_bytes = vec![0u8; 16];
    tampered_bytes[..3].copy_from_slice(&[0x4E, 0x45, 0x53]);
    tampered_bytes.extend_from_slice(&tampered_payload);
    std::fs::write(&tampered_source, &tampered_bytes).unwrap();

    let rom = make_rom("dest.nes", 256, PAYLOAD_CRC, PAYLOAD_MD5, PAYLOAD_SHA1);
    let err = write_stripped_rom(
        &ProgressBar::hidden(),
        &tampered_source,
        &destination,
        &header,
        &rules,
        &rom,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("CRC mismatch"), "{}", err);
    assert!(!has_part_files(dir));
    assert_eq!(std::fs::read(&destination).unwrap(), b"existing");

    // Valid source bytes with mismatched expected MD5 fails MD5 check even when CRC passes
    let valid_source = dir.join("valid.nes");
    let mut valid_bytes = vec![0u8; 16];
    valid_bytes[..3].copy_from_slice(&[0x4E, 0x45, 0x53]);
    valid_bytes.extend_from_slice(&payload_bytes());
    std::fs::write(&valid_source, &valid_bytes).unwrap();

    let bad_md5_rom = make_rom(
        "dest.nes",
        256,
        PAYLOAD_CRC,
        "00000000000000000000000000000000",
        PAYLOAD_SHA1,
    );
    let err = write_stripped_rom(
        &ProgressBar::hidden(),
        &valid_source,
        &destination,
        &header,
        &rules,
        &bad_md5_rom,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("MD5 mismatch"), "{}", err);
    assert!(!has_part_files(dir));
    assert_eq!(std::fs::read(&destination).unwrap(), b"existing");

    // Valid source bytes with mismatched expected SHA1 fails SHA1 check even when CRC and MD5 pass
    let bad_sha1_rom = make_rom(
        "dest.nes",
        256,
        PAYLOAD_CRC,
        PAYLOAD_MD5,
        "0000000000000000000000000000000000000000",
    );
    let err = write_stripped_rom(
        &ProgressBar::hidden(),
        &valid_source,
        &destination,
        &header,
        &rules,
        &bad_sha1_rom,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("SHA1 mismatch"), "{}", err);
    assert!(!has_part_files(dir));
    assert_eq!(std::fs::read(&destination).unwrap(), b"existing");
}
