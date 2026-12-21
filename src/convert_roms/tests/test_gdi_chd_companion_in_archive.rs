use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

const WARNING: &str = "Companion ROM \"IP.BIN\" is in an archive";

/// Converts to `format` two GDI games in CHDs, the `IP.BIN` of the first alone
/// in an archive of that format, and checks that the first stays as it was and
/// that the second is converted.
async fn assert_skipped(format: &str) {
    // given
    let (mut env, folder) = TestEnv::with_gdi_companion_in_archive(format).await;
    env.run(&["config", "--unset", "PREFER_FORMAT"])
        .await
        .unwrap();
    env.import_roms(&[&folder]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let before = bad_gdi_game_rows(&mut env).await;
    assert_eq!(before.1, Completion::Full as i64);

    // when, then
    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", format, "-a"],
        WARNING,
    )
    .await;
    assert_eq!(bad_gdi_game_rows(&mut env).await, before);
    let extension = format.to_lowercase();
    assert!(
        system_directory
            .join(format!("{GOOD_GDI_GAME}.{extension}"))
            .is_file()
    );
}

#[tokio::test]
async fn test_7z() {
    assert_skipped("7Z").await;
}

#[tokio::test]
async fn test_zip() {
    assert_skipped("ZIP").await;
}

#[tokio::test]
async fn test_prefer_format() {
    // given
    let (mut env, folder) = TestEnv::with_gdi_companion_in_archive("7Z").await;
    let (rows, _) = bad_gdi_game_rows(&mut env).await;
    let archive = rows.into_iter().find_map(|(_, path)| path).unwrap();
    let archive = env.rom_directory.join(archive);
    let bytes = std::fs::read(&archive).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when the import of the sheet and the CHD converts the game
    env.import_roms(&[&folder]).await;

    // then every file stays as it is
    let output = term.contents();
    assert!(output.contains(WARNING), "{output}");
    assert!(std::fs::read(&archive).unwrap() == bytes);
    let (rows, completion) = bad_gdi_game_rows(&mut env).await;
    assert_eq!(completion, Completion::Full as i64);
    for (name, path) in rows {
        let extension = match name.as_str() {
            "IP.BIN" => SEVENZIP_EXTENSION,
            "disc.gdi" => GDI_EXTENSION,
            _ => CHD_EXTENSION,
        };
        let path = env.rom_directory.join(path.unwrap());
        assert!(path.is_file());
        assert_eq!(path.extension(), Some(OsStr::new(extension)), "{name}");
    }
}
