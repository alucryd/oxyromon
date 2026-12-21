use super::*;
use crate::test_support::TestEnv;
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn test() {
    // given a GDI set in the library, a track it was imported without since put in its folder
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let folder = &set.games[0].folder;
    let dump = gdi_dump(&env, folder, "bad", Some("track03.bin"));
    env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 4);
    let system = env.system().await;
    let game_directory = env.system_directory(&system).await.join("Game A");
    std::fs::copy(
        folder.join("track03.bin"),
        game_directory.join("track03.bin"),
    )
    .unwrap();

    // and a track already in the database that reading would fail on
    // (root ignores the permission, and then reads it)
    std::fs::set_permissions(
        game_directory.join("track01.bin"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();

    // when
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then only the new track is read, and joins its game
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 5);
}
