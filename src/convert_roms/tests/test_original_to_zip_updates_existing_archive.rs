use super::*;
use crate::archive::ArchiveCompression;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20230527) (PSN).dat").await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    let pkg_path = env.fixture("UP0001-BLUS00001.pkg").await;
    let rap_path = env.fixture("prfgmHWxGNxsfJ.rap").await;
    env.import_roms(&[&pkg_path]).await;
    env.import_roms(&[&rap_path]).await;

    // Pre-existing system-scoped romfile row at the target ZIP path (for
    // example, an orphaned row left behind by an earlier purge or rename).
    let target_zip = system_directory.join("Test Game (USA, Europe) (DLC).zip");
    let target_zip_stored = env.stored_path(&target_zip);
    let existing_id = create_romfile(
        &mut env.connection,
        &target_zip_stored,
        0,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();

    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 2);
    let mut romfiles_by_id: HashMap<i64, Romfile> = HashMap::new();
    for rom in &roms {
        let rf = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        romfiles_by_id.insert(rf.id, rf);
    }
    let game = find_game_by_id(&mut env.connection, roms[0].game_id).await;

    to_archive(
        &mut env.connection,
        &env.progress_bar,
        &system,
        HashMap::from([(game.id, game)]),
        IndexMap::from([(roms[0].game_id, roms)]),
        romfiles_by_id,
        archive::ArchiveType::Zip,
        false,
        false,
        true,
        &None,
        &ArchiveCompression::Default,
        false,
    )
    .await
    .unwrap();

    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(romfiles[0].id, existing_id);
    assert_eq!(romfiles[0].system_id, Some(system.id));
    assert!(romfiles[0].size > 0);

    let all_roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(all_roms.len(), 2);
    assert!(all_roms.iter().all(|r| r.romfile_id == Some(existing_id)));
    let entries = romfiles[0]
        .as_common(&mut env.connection)
        .await
        .unwrap()
        .as_archive(&env.progress_bar, None)
        .await
        .unwrap();
    assert_eq!(entries.len(), 2);
}
