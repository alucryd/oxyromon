use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two GDI sets sharing their sheet, audio track and IP.BIN, the first without its
    // last track, the second without the audio track
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let folder = &set.games[0].folder;
    for (game, name, bad_track) in [
        (&set.games[0], "bad-a", "track03.bin"),
        (&set.games[1], "bad-b", "track02.raw"),
    ] {
        let dump = gdi_dump(&env, &game.folder, name, Some(bad_track));
        env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
            .await
            .unwrap();
    }
    assert_eq!(env.romfiles().await.len(), 8);

    // when
    let dump = gdi_dump(&env, folder, "good-a", None);
    env.run(&["import-roms", "-u", "first", dump.to_str().unwrap()])
        .await
        .unwrap();

    // then the first game gets its track, and the second none of the first's
    assert_eq!(
        file_names(&system_directory.join("Game A")),
        file_names(folder)
    );
    assert_eq!(
        file_names(&system_directory.join("Game B")),
        ["IP.BIN", "disc.gdi", "track01.bin", "track03.bin"]
    );
    assert_eq!(env.romfiles().await.len(), 9);
    assert_eq!(
        file_names(&dump),
        ["IP.BIN", "disc.gdi", "track01.bin", "track02.raw"]
    );
}
