use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two games that name their ROM alike, the second's file in the
    // trash, listed
    let mut env = TestEnv::new().await;
    env.import_games_dat(
        "Test System",
        "20260101",
        &[
            ("Alpha (USA)", &[("1.rom", b"a")]),
            ("Beta (Japan)", &[("1.rom", b"b")]),
        ],
    )
    .await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    for bytes in [b"a", b"b"] {
        let path = env.tmp_directory.join("1.rom");
        std::fs::write(&path, bytes).unwrap();
        env.import_roms(&[&path]).await;
    }
    env.set_string("GAME_SUBFOLDERS", "never", system.id).await;
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();
    let romfiles = find_romfiles_in_trash(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);

    // when other runs move it out of the trash, and the first's to its place,
    // before the prompt is answered
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    env.set_string("GAME_SUBFOLDERS", "never", system.id).await;
    env.run(&["sort-roms", "-a", "-y", "-o", "JP"])
        .await
        .unwrap();
    purge_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
        "trashed",
        romfiles,
    )
    .await
    .unwrap();

    // then both games keep their files, the first's not having been listed
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
    let directory = env.system_directory(&system).await;
    for (path, bytes) in [("1G1R/1.rom", b"b"), ("Trash/1.rom", b"a")] {
        assert_eq!(std::fs::read(directory.join(path)).unwrap(), bytes);
    }
}
