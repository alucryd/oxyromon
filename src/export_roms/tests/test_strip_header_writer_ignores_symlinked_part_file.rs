#[cfg(unix)]
use super::strip_header_support::*;
#[cfg(unix)]
use super::*;
#[cfg(unix)]
use crate::test_support::TestEnv;

#[cfg(unix)]
#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let dir = &env.tmp_directory;
    let source = dir.join("source.nes");
    let destination = dir.join("dest.nes");
    let victim = dir.join("victim.nes");
    let planted_part = dir.join("dest.nes.part");

    let payload = payload_bytes();
    let mut rom_bytes = vec![0u8; 16];
    rom_bytes[..3].copy_from_slice(&[0x4E, 0x45, 0x53]);
    rom_bytes.extend_from_slice(&payload);
    std::fs::write(&source, &rom_bytes).unwrap();
    std::fs::write(&victim, b"precious-library-data").unwrap();
    std::os::unix::fs::symlink(&victim, &planted_part).unwrap();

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

    assert!(stripped);
    assert_eq!(std::fs::read(&destination).unwrap(), payload);
    assert_eq!(std::fs::read(&victim).unwrap(), b"precious-library-data");

    // Checksum failure also leaves the planted symlink target untouched
    let mut tampered = rom_bytes;
    tampered[20] ^= 0xFF;
    let tampered_source = dir.join("tampered.nes");
    std::fs::write(&tampered_source, &tampered).unwrap();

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
    assert_eq!(std::fs::read(&victim).unwrap(), b"precious-library-data");
    assert_eq!(std::fs::read(&destination).unwrap(), payload);
}
