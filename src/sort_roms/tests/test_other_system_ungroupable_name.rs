use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // Another system, imported ungrouped, is named so the grouping pattern does
    // not split it, then grouped.
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    crate::config::set_bool(&mut env.connection, "GROUP_SUBSYSTEMS", false, None).await;
    let system = env.system().await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let dat = env.fixture_source("Nintendo - Nintendo Entertainment System (20261115).dat");
    env.run(&["import-dats", "-n", "Foo(Bar)", dat.to_str().unwrap()])
        .await
        .unwrap();
    let other = crate::database::find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|other| other.id != system.id)
        .unwrap();
    env.set_bool("GROUP_SUBSYSTEMS", true, other.id).await;

    env.run(&["sort-roms", "-s", "Test System", "-y", "-o", "US"])
        .await
        .unwrap();

    // The sort went through, and the other system keeps its name ungrouped.
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/1G1R/Test Game (USA, Europe).rom");
    assert!(env.romfile_path(&romfile).is_file());
    let other_directory = env.system_directory(&other).await;
    assert_eq!(other_directory, env.rom_directory.join("Foo(Bar)"));
}
