use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn an_unusable_replacement_keeps_the_patch_and_invalidates_its_delta() {
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let input = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&input]).await;
    let system = env.system().await;
    let rom = env.roms_with_romfiles(&system).await[0].id;
    let ips = env.fixture("Test Game (USA, Europe).ips").await;
    let args = [
        "import-patches",
        ips.to_str().unwrap(),
        "--rom",
        &rom.to_string(),
        "--force",
    ];
    env.run(&args).await.unwrap();
    let patch = find_patches_by_rom_id(&mut env.connection, rom).await[0].romfile_id;
    let delta = find_romfiles_by_parent_id(&mut env.connection, patch).await;
    assert_eq!(delta.len(), 1);
    let path = env.rom_directory.join(&delta[0].path);
    assert!(path.is_file());
    std::fs::write(&ips, b"PATCHbroken").unwrap();
    env.run(&args).await.unwrap();
    assert!(!path.exists());
    assert!(
        find_romfiles_by_parent_id(&mut env.connection, patch)
            .await
            .is_empty()
    );
    let original = find_romfile_by_id(&mut env.connection, patch).await;
    assert_eq!(
        std::fs::read(env.rom_directory.join(original.path)).unwrap(),
        b"PATCHbroken"
    );
}
