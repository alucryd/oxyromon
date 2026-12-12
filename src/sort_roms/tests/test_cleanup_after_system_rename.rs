use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // A system outside the global ROM directory changes name after import.
    let dat = "Test System (20200721).dat";
    let mut env = TestEnv::with_dat(dat).await;
    let system = env.system().await;
    let root = env.sibling_directory("Other ROMs");
    env.set_system_rom_directory(&system, &root).await;
    let old_directory = env.system_directory(&system).await;
    let name = "Test Game (USA, Europe).rom";
    let rom = env.fixture(name).await;
    env.import_roms(&[&rom]).await;
    let dat = env.fixture_source(dat);
    env.run(&["import-dats", "-f", "-n", "Renamed", dat.to_str().unwrap()])
        .await
        .unwrap();
    assert!(old_directory.join(name).is_file());

    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // The old directory is no longer under any managed root.
    let romfile = env.single_romfile().await;
    assert_eq!(root.join(&romfile.path), root.join("Renamed").join(name));
    assert!(root.join(&romfile.path).is_file());
    assert!(!old_directory.join(name).exists());
    assert!(old_directory.is_dir());
}
