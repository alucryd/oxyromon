use crate::database::{find_games_by_system_id, find_systems};
use crate::model::Completion;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given two systems sharing a folder, a game of the first listing an image
    // and its namesake of the second a disk, both linked to the one CHD at the
    // place they share, and an update of the second system's DAT giving the
    // disk another SHA-1
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let game = "Test Game (USA, Europe) (ISO)";
    let held = "Test Game (USA, Europe) (ISO).chd";
    let held_sha1 = chd_sha1(&env.fixture_source(held)).await;
    let other_sha1 =
        chd_sha1(&env.fixture_source("Test Game (USA, Europe) (Single Track).chd")).await;
    let chd_path = env.fixture(held).await;
    env.import_roms(&[&chd_path]).await;
    env.import_game_disk_dat(
        "Test System (More)",
        &[(game, None, &[("disk", &held_sha1)])],
    )
    .await;
    let systems = find_systems(&mut env.connection).await;
    let [first, second] = systems.as_slice() else {
        panic!("expected two systems");
    };
    assert_eq!(first.name, "Test System");
    let system_directory = env.system_directory(first).await;
    assert_eq!(env.system_directory(second).await, system_directory);
    env.run(&["import-roms", "-f", system_directory.to_str().unwrap()])
        .await
        .unwrap();
    env.update_game_disk_dat(
        "Test System (More)",
        &[(game, None, &[("disk", &other_sha1)])],
    )
    .await;
    let romfile = env.single_romfile().await;
    let chd_path = env.romfile_path(&romfile);
    for system in [first, second] {
        let roms = env.roms_with_romfiles(system).await;
        assert_eq!(roms.len(), 1, "{}", system.name);
        assert_eq!(roms[0].romfile_id, Some(romfile.id), "{}", system.name);
    }

    // when the second system alone is checked
    env.run(&["check-roms", "-s", "Test System (More)"])
        .await
        .unwrap();

    // then the CHD stays the first system's image, its game complete, and the
    // second system's game, whose disk it does not hold, is no longer complete
    assert!(chd_path.is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
    assert_eq!(env.roms_with_romfiles(first).await.len(), 1);
    assert!(env.roms_with_romfiles(second).await.is_empty());
    let games = find_games_by_system_id(&mut env.connection, first.id).await;
    let image_game = games.iter().find(|candidate| candidate.name == game);
    assert_eq!(image_game.unwrap().completion, Completion::Full as i64);
    let games = find_games_by_system_id(&mut env.connection, second.id).await;
    assert_eq!(games[0].completion, Completion::None as i64);
}
