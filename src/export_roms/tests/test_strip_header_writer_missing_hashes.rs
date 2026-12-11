use super::strip_header_support::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let dir = &env.tmp_directory;
    let source = dir.join("source.nes");
    let destination = dir.join("dest.nes");
    std::fs::write(&destination, b"existing").unwrap();

    let mut rom_bytes = vec![0u8; 16];
    rom_bytes[..3].copy_from_slice(&[0x4E, 0x45, 0x53]);
    rom_bytes.extend_from_slice(&payload_bytes());
    std::fs::write(&source, &rom_bytes).unwrap();

    let header = make_header(16);
    let rules = [make_rule(0, "4E4553")];
    let mut rom = make_rom("dest.nes", 256, PAYLOAD_CRC, PAYLOAD_MD5, PAYLOAD_SHA1);
    rom.crc = None;
    rom.md5 = None;
    rom.sha1 = None;

    let err = write_stripped_rom(
        &ProgressBar::hidden(),
        &source,
        &destination,
        &header,
        &rules,
        &rom,
    )
    .await
    .unwrap_err()
    .to_string();

    assert!(err.contains("Missing checksums"), "{err}");
    assert!(!has_part_files(dir));
    assert_eq!(std::fs::read(&destination).unwrap(), b"existing");
}
