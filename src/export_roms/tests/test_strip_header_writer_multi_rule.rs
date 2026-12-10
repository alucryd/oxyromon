use super::strip_header_support::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let dir = &env.tmp_directory;
    let payload = payload_bytes();
    let header = make_header(128);
    let rules = [
        make_rule(1, "415441524937383030"),
        make_rule(100, "41435455414C"),
    ];

    let mut matching_bytes = vec![0u8; 128];
    matching_bytes[1..10].copy_from_slice(b"ATARI7800");
    matching_bytes[100..106].copy_from_slice(b"ACTUAL");
    matching_bytes.extend_from_slice(&payload);

    let source_match = dir.join("match.a78");
    let dest_match = dir.join("out_match.a78");
    std::fs::write(&source_match, &matching_bytes).unwrap();
    let rom_stripped = make_rom("out_match.a78", 256, PAYLOAD_CRC, PAYLOAD_MD5, PAYLOAD_SHA1);

    let stripped = write_stripped_rom(
        &ProgressBar::hidden(),
        &source_match,
        &dest_match,
        &header,
        &rules,
        &rom_stripped,
    )
    .await
    .unwrap();

    assert!(stripped);
    assert_eq!(std::fs::read(&dest_match).unwrap(), payload);
    assert!(!has_part_files(dir));

    let mut mismatch_bytes = vec![0u8; 128];
    mismatch_bytes[1..10].copy_from_slice(b"ATARI7800");
    mismatch_bytes[100..106].copy_from_slice(b"XXXXXX");
    mismatch_bytes.extend_from_slice(&payload);

    let source_mismatch = dir.join("mismatch.a78");
    let dest_mismatch = dir.join("out_mismatch.a78");
    std::fs::write(&source_mismatch, &mismatch_bytes).unwrap();
    let rom_full = make_rom(
        "out_mismatch.a78",
        384,
        FULL_384_MISMATCH_CRC,
        FULL_384_MISMATCH_MD5,
        FULL_384_MISMATCH_SHA1,
    );

    let stripped_mismatch = write_stripped_rom(
        &ProgressBar::hidden(),
        &source_mismatch,
        &dest_mismatch,
        &header,
        &rules,
        &rom_full,
    )
    .await
    .unwrap();

    assert!(!stripped_mismatch);
    assert_eq!(std::fs::read(&dest_mismatch).unwrap(), mismatch_bytes);
    assert!(!has_part_files(dir));
}
