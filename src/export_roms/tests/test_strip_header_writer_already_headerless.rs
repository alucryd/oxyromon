use super::strip_header_support::*;
use super::*;
use tempfile::tempdir;

#[tokio::test]
async fn test() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("source.nes");
    let destination = dir.path().join("dest.nes");

    let payload = payload_bytes();
    assert_eq!(payload.len(), 256);
    std::fs::write(&source, &payload).unwrap();

    let header = make_header(16);
    let rules = [make_rule(0, "4E4553")];
    let rom = make_rom("dest.nes", 256, PAYLOAD_CRC, PAYLOAD_MD5, PAYLOAD_SHA1);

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

    assert!(!stripped);
    assert_eq!(std::fs::read(&destination).unwrap(), payload);
    assert!(!has_part_files(dir.path()));
}
