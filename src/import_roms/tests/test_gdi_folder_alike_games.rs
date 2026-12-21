use super::*;
use crate::test_support::{RecordingTerm, SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given two GDI games alike to the last file, a third that shares their sheet, and folders
    // that are no game's by name
    let mut env = TestEnv::new().await;
    let [game_a, mut game_b] = gdi_games_sharing_tracks();
    game_b.seed = game_a.seed;
    let game_c = SyntheticGdiSpec {
        game_name: "Game C",
        seed: 33,
        ..Default::default()
    };
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &[game_a, game_b, game_c]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let folder = &set.games[0].folder;
    let dump = gdi_dump(&env, folder, "Game B dump", None);

    // when skipping, then neither gets the files
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();
    let output = term.contents();
    assert!(output.contains("Multiple matches, skipping"), "{output}");
    assert!(env.romfiles().await.is_empty());
    assert_eq!(file_names(&dump), file_names(folder));

    // when taking the first, then the game closest to the folder's name gets them
    env.run(&["import-roms", "-u", "first", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert!(system_directory.join("Game B").join("disc.gdi").is_file());
    assert!(!system_directory.join("Game A").exists());

    // and never the third, whose tracks are others
    let dump = gdi_dump(&env, folder, "Game C dump", None);
    env.run(&["import-roms", "-u", "first", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert!(system_directory.join("Game A").join("disc.gdi").is_file());
    assert!(!system_directory.join("Game C").exists());
}
