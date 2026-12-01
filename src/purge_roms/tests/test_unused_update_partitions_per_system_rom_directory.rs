use super::*;
use crate::test_support::TestEnv;
use tokio::fs;

#[tokio::test]
async fn test() {
    // given: a legacy lossless WUA with its `.update-partitions` store, under
    // the system's ROM_DIRECTORY inside the global one, and an entry it does
    // not name
    let mut env = TestEnv::with_dat("Test System (20261025) (WUD).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.rom_directory.join("NoIntro");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    assert!(system_directory.starts_with(&system_rom_directory));
    fs::create_dir_all(&system_directory).await.unwrap();

    let wua = system_directory.join("Test Game (USA).wua");
    let store = system_directory.join(STORE_DIR);
    let keys = wux_rs::load_keys(&env.fixture_source("Test Game (USA).keys.txt")).unwrap();
    wux_rs::to_wua(
        &[&env.fixture_source("Test Game (USA).wux")],
        &wua,
        &keys,
        Some(&store),
        &mut |_| {},
    )
    .unwrap();
    env.import_roms(&[&wua]).await;
    assert!(wua.is_file());
    let entry = store.join(&wux_rs::store_entries(&wua).unwrap()[0]);
    assert!(entry.is_file());
    let unused = store.join("unused");
    fs::write(&unused, b"unused").await.unwrap();

    // when
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

    // then: the WUA is read where it is, so the entry it names is kept and
    // the other deleted
    assert!(entry.is_file());
    assert!(!unused.exists());
}
