use super::*;
use crate::test_support::TestEnv;
use tokio::fs;

#[tokio::test]
async fn test() {
    // Obsolete stubs are the last files in 1G1R and the global trash.
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let one_region = system_directory.join("1G1R");
    let trash = env.rom_directory.join("Trash");
    for directory in [&one_region, &trash] {
        fs::create_dir_all(directory).await.unwrap();
        let path = directory.join("Clone.zip");
        fs::write(&path, EMPTY_ZIP).await.unwrap();
        let stored_path = env.stored_path(&path);
        create_romfile(
            &mut env.connection,
            &stored_path,
            EMPTY_ZIP.len() as u64,
            RomfileType::Stub,
            Some(system.id),
        )
        .await
        .unwrap();
    }

    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    assert!(env.romfiles().await.is_empty());
    assert!(!one_region.exists());
    assert!(system_directory.is_dir());
    assert!(!trash.join("Clone.zip").exists());
    assert!(trash.is_dir());
}
