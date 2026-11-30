use super::merged_set::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a merged set whose system has a directory beneath the global one,
    // and a ZIP of another system, which uses the global directory, stored at
    // the path a clone's ZIP takes relative to the set's directory
    let mut env = TestEnv::new().await;
    let (system, system_rom_directory) = import_split_set_beneath(&mut env, "MAME").await;
    let system_directory = env.system_directory(&system).await;
    rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;
    env.import_dats(&["Test System (20200721).dat"]).await;
    let other = find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|found| found.name == "Test System")
        .unwrap();
    let other_path = env.rom_directory.join(
        system_directory
            .strip_prefix(&system_rom_directory)
            .unwrap()
            .join("Test Clone 1.zip"),
    );
    std::fs::create_dir_all(other_path.parent().unwrap()).unwrap();
    std::fs::copy(
        env.fixture_source("Test Game (USA, Europe).rom.zip"),
        &other_path,
    )
    .unwrap();
    let other_id = CommonRomfile::from_path(&other_path)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(other.id),
        )
        .await
        .unwrap();
    let other_before = find_romfile_by_id(&mut env.connection, other_id).await;

    // when it is split
    let result = env.run(&["rebuild-roms", "--all", "-m", "SPLIT"]).await;

    // then the split stops at the clone, whose ZIP's path the other system's
    // row holds, and that ZIP and its row are left as they were
    let error = result.unwrap_err();
    assert!(error.to_string().contains("Test Clone 1.zip"), "{error:#}");
    assert_eq!(entry_names(&other_path), ["Test Game (USA, Europe).rom"]);
    let other_after = find_romfile_by_id(&mut env.connection, other_id).await;
    assert_eq!(other_after.path, other_before.path);
    assert_eq!(other_after.size, other_before.size);
    assert_eq!(other_after.system_id, Some(other.id));
    assert!(
        find_roms_by_romfile_id(&mut env.connection, other_id)
            .await
            .is_empty()
    );
}
