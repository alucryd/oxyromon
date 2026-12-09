use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;

    let romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&romfile);
    let mut bytes = std::fs::read(&library_path).unwrap();
    bytes[20] ^= 0xFF;
    std::fs::write(&library_path, &bytes).unwrap();

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    let sentinel = destination.join(EXPORTED_ZIP);
    std::fs::write(&sentinel, b"existing-zip-sentinel").unwrap();

    let result = env
        .run(&[
            "export-roms",
            "-s",
            &system.name,
            "-f",
            "ZIP",
            "--strip-header",
            "-d",
            destination.to_str().unwrap(),
        ])
        .await;

    assert!(result.is_err());
    assert!(!has_part_files(&destination));
    assert!(!has_staging_dirs(&destination));
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"existing-zip-sentinel");
}
