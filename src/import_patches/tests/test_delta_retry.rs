use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn retry_when_the_source_arrives_and_protect_unmanaged_files() {
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let system = env.system().await;
    let game = find_games_by_system_id(&mut env.connection, system.id).await[0].id;
    let rom = find_roms_by_game_id_no_parents(&mut env.connection, game).await[0].id;
    let bps = env.fixture("Test Game (USA, Europe).bps").await;
    let args = [
        "import-patches",
        bps.to_str().unwrap(),
        "--rom",
        &rom.to_string(),
    ];
    env.run(&args).await.unwrap();
    let patch = find_patches_by_rom_id(&mut env.connection, rom).await[0].romfile_id;
    assert!(
        find_romfiles_by_parent_id(&mut env.connection, patch)
            .await
            .is_empty()
    );
    let kept = find_romfile_by_id(&mut env.connection, patch).await;
    let original = env.rom_directory.join(kept.path);
    std::fs::copy(&original, &bps).unwrap();

    let input = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&input]).await;
    let path = original.with_extension("delta");
    std::fs::write(&path, b"mine").unwrap();
    env.run(&args).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
    assert!(
        find_romfiles_by_parent_id(&mut env.connection, patch)
            .await
            .is_empty()
    );

    std::fs::remove_file(&path).unwrap();
    env.run(&args).await.unwrap();
    assert_eq!(
        find_patches_by_rom_id(&mut env.connection, rom).await.len(),
        1
    );
    assert_eq!(
        find_romfiles_by_parent_id(&mut env.connection, patch)
            .await
            .len(),
        1
    );
    assert!(path.is_file());
    assert_eq!(
        std::fs::read(original).unwrap(),
        std::fs::read(bps).unwrap()
    );
}
