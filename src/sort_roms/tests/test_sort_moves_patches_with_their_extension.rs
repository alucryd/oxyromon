use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a patched ROM
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let rom_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom_path]).await;
    let system = env.system().await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id;
    let patch_path = env.fixture("Test Game (USA, Europe).bps").await;
    env.run(&[
        "import-patches",
        patch_path.to_str().unwrap(),
        "--rom",
        &rom_id.to_string(),
    ])
    .await
    .unwrap();

    // when: sorted into 1G1R
    env.run(&["sort-roms", "-s", system.name.as_str(), "-o", "US", "-y"])
        .await
        .unwrap();

    // then: the patch moved beside it, still a BPS
    let patch = find_patches_by_rom_id(&mut env.connection, rom_id).await[0].romfile_id;
    let patch = find_romfile_by_id(&mut env.connection, patch).await;
    assert!(patch.path.ends_with("1G1R/Test Game (USA, Europe).bps"));
    assert!(env.rom_directory.join(&patch.path).is_file());
    let children = find_romfiles_by_parent_id(&mut env.connection, patch.id).await;
    assert_eq!(children.len(), 1);
    assert!(
        children[0]
            .path
            .ends_with("1G1R/Test Game (USA, Europe).delta")
    );
    assert!(env.rom_directory.join(&children[0].path).is_file());
    assert!(find_orphan_romfiles(&mut env.connection).await.is_empty());
    let rom = find_rom_by_id_opt(&mut env.connection, rom_id)
        .await
        .unwrap();
    let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
    assert!(env.rom_directory.join(&romfile.path).is_file());
}
