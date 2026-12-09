use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    let library_romfile = env.single_romfile().await;
    let library_zip = env.romfile_path(&library_romfile);
    let library_dir = library_zip.parent().unwrap();
    let expected_headered = std::fs::read(env.fixture_source(HEADERED_FIXTURE)).unwrap();

    let err = env
        .run(&[
            "export-roms",
            "-s",
            &system.name,
            "-f",
            "ZIP",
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
    assert_eq!(
        read_zip_entries(&library_zip),
        vec![(EXPORTED_NES_ROM.to_owned(), expected_headered)]
    );
    assert!(!has_staging_dirs(library_dir));
}
