use super::strip_header_support::*;
use super::*;
use tempfile::tempdir;

#[tokio::test]
async fn test() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("source.nes");
    let destination = dir.path().join("dest.v1.nes");

    let payload = payload_bytes();
    let mut rom_bytes = vec![0u8; 16];
    rom_bytes[..3].copy_from_slice(&[0x4E, 0x45, 0x53]);
    rom_bytes.extend_from_slice(&payload);
    assert_eq!(rom_bytes.len(), 272);
    std::fs::write(&source, &rom_bytes).unwrap();

    let header = make_header(16);
    let rules = [make_rule(0, "4E4553")];
    let rom = make_rom("dest.v1.nes", 256, PAYLOAD_CRC, PAYLOAD_MD5, PAYLOAD_SHA1);

    let stripped = write_stripped_rom(
        &ProgressBar::hidden(),
        &source,
        &destination,
        &header,
        &rules,
        &rom,
    )
    .await
    .unwrap();

    assert!(stripped);
    assert_eq!(std::fs::read(&destination).unwrap(), payload);
    assert!(!has_part_files(dir.path()));
}
