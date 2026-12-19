use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn a_rom_under_its_system_s_custom_extension_gets_its_delta() {
    let mut env = TestEnv::new().await;
    let dat = env.fixture_source("Test System (20240908) (Patches).dat");
    env.run(&["import-dats", dat.to_str().unwrap(), "-e", "bin"])
        .await
        .unwrap();
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let system = env.system().await;
    let rom = env.roms_with_romfiles(&system).await.swap_remove(0);
    let stored = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
    assert!(stored.path.ends_with(".bin"));

    let bps = env.fixture("Test Game (USA, Europe).bps").await;
    env.run(&[
        "import-patches",
        bps.to_str().unwrap(),
        "--rom",
        &rom.id.to_string(),
    ])
    .await
    .unwrap();

    let patch = find_patches_by_rom_id(&mut env.connection, rom.id).await[0].romfile_id;
    let deltas = find_romfiles_by_parent_id(&mut env.connection, patch).await;
    assert_eq!(deltas.len(), 1);
    assert!(env.rom_directory.join(&deltas[0].path).is_file());
}
