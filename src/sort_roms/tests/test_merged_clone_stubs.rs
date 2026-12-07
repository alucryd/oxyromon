use super::*;
use crate::rebuild_roms::merged_set::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a merged set with clone stubs on
    let mut env = TestEnv::new().await;
    import_split_set(&mut env).await;
    let system = rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;
    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then each clone has an empty ZIP beside its parent's, tracked
    for clone in ["Test Clone 1.zip", "Test Clone 2.zip"] {
        let path = system_directory.join(clone);
        assert_eq!(std::fs::read(&path).unwrap(), EMPTY_ZIP, "{clone}");
        assert!(entry_names(&path).is_empty());
    }
    assert_eq!(stubs(&mut env.connection, system.id).await.len(), 2);

    // and purging orphans and foreign files leaves them
    env.run(&["purge-roms", "-o", "-f", "-y"]).await.unwrap();
    assert!(system_directory.join("Test Clone 1.zip").is_file());
    assert_eq!(stubs(&mut env.connection, system.id).await.len(), 2);

    // as does sorting again
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert!(system_directory.join("Test Clone 1.zip").is_file());
    assert_eq!(stubs(&mut env.connection, system.id).await.len(), 2);

    // and a stub deleted by hand is written again, its record replaced
    std::fs::remove_file(system_directory.join("Test Clone 1.zip")).unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert!(system_directory.join("Test Clone 1.zip").is_file());
    assert_eq!(stubs(&mut env.connection, system.id).await.len(), 2);

    // when turned off
    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        false,
        Some(system.id),
    )
    .await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then they are gone, and the set as it was
    assert!(!system_directory.join("Test Clone 1.zip").exists());
    assert!(!system_directory.join("Test Clone 2.zip").exists());
    assert!(stubs(&mut env.connection, system.id).await.is_empty());
    assert_merged(&mut env.connection, &system).await;
}

async fn stubs(connection: &mut SqliteConnection, system_id: i64) -> Vec<String> {
    find_romfiles_owned_by_system_id(connection, system_id)
        .await
        .into_iter()
        .filter(|romfile| romfile.romfile_type == RomfileType::Stub as i64)
        .map(|romfile| romfile.path)
        .collect()
}
