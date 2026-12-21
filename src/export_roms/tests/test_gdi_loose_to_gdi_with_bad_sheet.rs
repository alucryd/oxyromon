use super::*;

#[tokio::test]
async fn test() {
    // given two loose GDI games, the first's sheet naming a track its game does not have
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.folder.as_path(), iso_game.folder.as_path()])
        .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::write(
        system_directory.join(GDI_BIN_GAME).join("disc.gdi"),
        "3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track09.bin 0\n",
    )
    .unwrap();

    // when, then the first is skipped with a warning and the other exported
    let destination = assert_only_exported(
        &mut env,
        "GDI",
        "GDI track \"track09.bin\" not found",
        GDI_ISO_GAME,
    )
    .await;
    assert_dir_hashes(
        &destination.join(GDI_ISO_GAME),
        &iso_game.file_hashes,
        &["IP.BIN"],
    );
}
