use crate::database::{
    find_games_by_system_id, find_roms_with_romfile_by_system_id,
    find_roms_without_romfile_by_size_and_sha1, update_rom_romfile,
};
use crate::model::Completion;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};
use crate::util::compute_system_completion;

#[tokio::test]
async fn test() {
    // given a CHD holding one of its game's two disks, linked to both, as an
    // import that saved two disks of one name to the same file left it
    let mut env = TestEnv::new().await;
    let held = "Test Game (USA, Europe) (ISO).chd";
    let held_sha1 = chd_sha1(&env.fixture_source(held)).await;
    let other_sha1 =
        chd_sha1(&env.fixture_source("Test Game (USA, Europe) (Single Track).chd")).await;
    env.import_game_disk_dat(
        "Test System (Software List)",
        &[(
            "gamea",
            None,
            &[("disc.1", &held_sha1), ("disc.2", &other_sha1)],
        )],
    )
    .await;
    let chd_path = env.fixture(held).await;
    env.import_roms(&[&chd_path]).await;
    let romfile = env.single_romfile().await;
    let other = find_roms_without_romfile_by_size_and_sha1(
        &mut env.connection,
        0,
        &other_sha1,
        None,
        &[],
        None,
    )
    .await
    .remove(0);
    update_rom_romfile(&mut env.connection, other.id, Some(romfile.id)).await;
    let system = env.system().await;
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .remove(0);
    assert_eq!(game.completion, Completion::Full as i64);
    let path = env.romfile_path(&romfile);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the CHD passes where it is, still the disk it holds, and the other
    // disk reads as missing, its game incomplete
    assert!(path.is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].name, "disc.1");
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .remove(0);
    assert_eq!(game.completion, Completion::Partial as i64);
    let output = term.contents();
    assert!(
        output.contains("\"disc.1.chd\" does not hold \"disc.2\"")
            && output.contains("All 1 files passed integrity check"),
        "unexpected output:\n{output}"
    );
}
