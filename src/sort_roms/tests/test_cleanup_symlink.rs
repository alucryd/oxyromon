use crate::test_support::TestEnv;
use tokio::fs;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let name = "Test Game (USA, Europe).rom";
    let rom = env.fixture(name).await;
    env.import_roms(&[&rom]).await;
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let source = directory.join("1G1R");
    let target = env.sibling_directory("Other ROMs").join("1G1R");
    fs::rename(&source, &target).await.unwrap();
    fs::symlink(&target, &source).await.unwrap();
    let note = source.join("我的 notes [1].txt");
    fs::write(&note, "keep").await.unwrap();

    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    let destination = directory.join(name);
    assert_eq!(
        env.single_romfile().await.path,
        env.stored_path(&destination)
    );
    assert_eq!(
        fs::read(destination).await.unwrap(),
        fs::read(env.fixture_source(name)).await.unwrap()
    );
    assert!(!target.join(name).exists());
    assert!(source.is_symlink());
    assert_eq!(fs::read_to_string(note).await.unwrap(), "keep");
}
