use super::strip_header_support::*;
use super::*;
use tempfile::tempdir;

#[tokio::test]
async fn test() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("truncated.nes");
    let destination = dir.path().join("dest.nes");
    std::fs::write(&source, b"NES\x1a\x00\x00\x00\x00").unwrap();

    let header = make_header(16);
    let rules = [make_rule(0, "4E45531A")];
    let rom = make_rom("dest.nes", 256, PAYLOAD_CRC, PAYLOAD_MD5, PAYLOAD_SHA1);

    let result = write_stripped_rom(
        &ProgressBar::hidden(),
        &source,
        &destination,
        &header,
        &rules,
        &rom,
    )
    .await;

    assert!(result.is_err());
    assert!(!has_part_files(dir.path()));
    assert!(!destination.exists());
}
