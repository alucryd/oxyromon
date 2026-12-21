use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two systems' GDI games sharing their sheet, audio track and IP.BIN, the first's
    // imported
    let mut env = TestEnv::new().await;
    let [game_a, game_b] = gdi_games_sharing_tracks();
    let set_a = env.create_synthetic_gdi_set("Dreamcast One", &[game_a]);
    let set_b = env.create_synthetic_gdi_set("Dreamcast Two", &[game_b]);
    for dat_path in [&set_a.dat_path, &set_b.dat_path] {
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let folder = set_a.games[0].folder.to_str().unwrap();
    env.run(&["import-roms", "-s", "Dreamcast One", folder])
        .await
        .unwrap();
    let before = romfiles_on_disk(&mut env).await;
    assert_eq!(before.len(), 5);

    // when the library is imported for both, deleting what is invalid or already there
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&[
        "import-roms",
        "-d",
        "-u",
        "skip",
        "-s",
        "Dreamcast %",
        &library,
    ])
    .await
    .unwrap();

    // then the second takes none of the first's files
    assert_eq!(romfiles_on_disk(&mut env).await, before);
}
