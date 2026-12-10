use super::strip_header_support::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let dir = &env.tmp_directory;
    let source = dir.join("truncated.nes");
    let destination = dir.join("dest.nes");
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
    assert!(!has_part_files(dir));
    assert!(!destination.exists());
}
