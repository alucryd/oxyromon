use super::strip_header_support::*;
use crate::test_support::TestEnv;

/// A symlink in the output directory leads to the library's file.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&romfile);
    let content = std::fs::read(&library_path).unwrap();
    let directory = env.tmp_directory.join("export");
    std::fs::create_dir(&directory).unwrap();
    let link = directory.join(EXPORTED_NES_ROM);
    std::os::unix::fs::symlink(&library_path, &link).unwrap();

    // when
    let error = env
        .run(&[
            "export-roms",
            "-s",
            &system.name,
            "-f",
            "ORIGINAL",
            "--strip-header",
            "-d",
            directory.to_str().unwrap(),
        ])
        .await
        .unwrap_err();

    // then
    assert!(
        error
            .to_string()
            .contains("Refusing to overwrite managed library file \""),
        "{error}"
    );
    assert_eq!(std::fs::read(&library_path).unwrap(), content);
    assert_eq!(std::fs::read_link(&link).unwrap(), library_path);
}
