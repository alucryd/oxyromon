use super::*;
use crate::test_support::{damage_header, damage_hunk};

/// Two GDI games in CHDs, the first's damaged by `damage`, given its bytes.
async fn damaged_gdi_chd(damage: fn(Vec<u8>) -> Vec<u8>) -> (TestEnv, SyntheticGdiGame) {
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
        .await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let system = env.system().await;
    let chd_path = env
        .system_directory(&system)
        .await
        .join(format!("{GDI_BIN_GAME}.chd"));
    let bytes = std::fs::read(&chd_path).unwrap();
    std::fs::write(&chd_path, damage(bytes)).unwrap();
    (env, iso_game)
}

#[tokio::test]
async fn test_to_gdi() {
    for damage in [damage_hunk, damage_header] {
        let (mut env, iso_game) = damaged_gdi_chd(damage).await;
        let destination = assert_only_exported(
            &mut env,
            "GDI",
            &format!("{GDI_BIN_GAME}.chd"),
            GDI_ISO_GAME,
        )
        .await;
        assert_dir_hashes(
            &destination.join(GDI_ISO_GAME),
            &iso_game.file_hashes,
            &["IP.BIN"],
        );
    }
}

#[tokio::test]
async fn test_to_original() {
    for damage in [damage_hunk, damage_header] {
        let (mut env, iso_game) = damaged_gdi_chd(damage).await;
        let destination = assert_only_exported(
            &mut env,
            "ORIGINAL",
            &format!("{GDI_BIN_GAME}.chd"),
            GDI_ISO_GAME,
        )
        .await;
        assert_dir_hashes(&destination.join(GDI_ISO_GAME), &iso_game.file_hashes, &[]);
    }
}

#[tokio::test]
async fn test_to_zip() {
    for damage in [damage_hunk, damage_header] {
        let (mut env, iso_game) = damaged_gdi_chd(damage).await;
        let archive = format!("{GDI_ISO_GAME}.zip");
        let destination =
            assert_only_exported(&mut env, "ZIP", &format!("{GDI_BIN_GAME}.chd"), &archive).await;
        assert_zip_hashes(&destination.join(archive), &iso_game.file_hashes);
    }
}
