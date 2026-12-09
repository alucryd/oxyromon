use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;

    let library_romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&library_romfile);
    let library_dir = library_path.parent().unwrap();
    let expected_headered = std::fs::read(env.fixture_source(HEADERED_FIXTURE)).unwrap();

    let err = env
        .run(&[
            "export-roms",
            "-s",
            &system.name,
            "-f",
            "ORIGINAL",
            "--strip-header",
            "-d",
            library_dir.to_str().unwrap(),
        ])
        .await
        .unwrap_err();

    assert!(
        err.to_string()
            .contains("Refusing to overwrite managed library file"),
        "{}",
        err
    );
    assert_eq!(std::fs::read(&library_path).unwrap(), expected_headered);
    assert!(!has_part_files(library_dir));
}
