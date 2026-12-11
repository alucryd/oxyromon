use super::strip_header_support::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let dir = &env.tmp_directory;
    let source = dir.join("source.nes");
    let destination = dir.join("dest.v1.nes");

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
    assert!(!has_part_files(dir));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let probe = dir.join("umask-probe");
        std::fs::File::create(&probe).unwrap();
        let expected_mode = std::fs::metadata(&probe).unwrap().permissions().mode() & 0o777;
        let actual_mode = std::fs::metadata(&destination)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(actual_mode, expected_mode);
    }
}
