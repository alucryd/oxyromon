use crate::database::{find_games_by_system_id, find_systems};
use crate::model::Completion;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given two systems sharing a folder, a game of each listing one disk, both
    // linked to the one CHD at the place they share, and an update of the
    // second system's DAT giving its game another disk
    let mut env = TestEnv::new().await;
    let held = "Test Game (USA, Europe) (ISO).chd";
    let held_sha1 = chd_sha1(&env.fixture_source(held)).await;
    let other_sha1 =
        chd_sha1(&env.fixture_source("Test Game (USA, Europe) (Single Track).chd")).await;
    env.import_mame_disk_dat(
        "Test System (CHDs)",
        &[("gamea", None, &[("disk", &held_sha1)])],
    )
    .await;
    env.import_mame_disk_dat(
        "Test System (More)",
        &[("gamea", None, &[("disk", &held_sha1)])],
    )
    .await;
    let systems = find_systems(&mut env.connection).await;
    let [first, second] = systems.as_slice() else {
        panic!("expected two systems");
    };
    assert_eq!(first.name, "Test System (CHDs)");
    let system_directory = env.system_directory(first).await;
    assert_eq!(env.system_directory(second).await, system_directory);
    let chd_path = system_directory.join("gamea").join("disk.chd");
    std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
    std::fs::copy(env.fixture_source(held), &chd_path).unwrap();
    let directory = system_directory.to_str().unwrap();
    env.run(&["import-roms", "-u", "first", directory])
        .await
        .unwrap();
    env.run(&["import-roms", "-u", "first", "-f", directory])
        .await
        .unwrap();
    env.update_mame_disk_dat(
        "Test System (More)",
        &[("gamea", None, &[("disk", &other_sha1)])],
    )
    .await;
    let romfile = env.single_romfile().await;
    for system in [first, second] {
        let roms = env.roms_with_romfiles(system).await;
        assert_eq!(roms.len(), 1, "{}", system.name);
        assert_eq!(roms[0].romfile_id, Some(romfile.id), "{}", system.name);
        let games = find_games_by_system_id(&mut env.connection, system.id).await;
        assert_eq!(games[0].completion, Completion::Full as i64);
    }

    // when the first system alone is checked
    env.run(&["check-roms", "-s", "Test System (CHDs)"])
        .await
        .unwrap();

    // then the CHD stays the first system's disk, and the second system's
    // game, whose disk it does not hold, is no longer complete
    assert!(chd_path.is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
    assert_eq!(env.roms_with_romfiles(first).await.len(), 1);
    assert!(env.roms_with_romfiles(second).await.is_empty());
    let games = find_games_by_system_id(&mut env.connection, first.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);
    let games = find_games_by_system_id(&mut env.connection, second.id).await;
    assert_eq!(games[0].completion, Completion::None as i64);
}
