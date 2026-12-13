use crate::test_support::TestEnv;
use std::os::unix::fs::PermissionsExt;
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

    // The ROM can move between writable children even when their parent is read-only.
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let source = directory.join("1G1R");
    let note = source.join("我的 notes [1].txt");
    fs::write(&note, "keep").await.unwrap();
    let trash = directory.join("Trash");
    fs::create_dir_all(&trash).await.unwrap();
    let permissions = fs::metadata(&directory).await.unwrap().permissions();
    fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o555))
        .await
        .unwrap();

    let result = env.run(&["sort-roms", "-a", "-y", "-r", "JP"]).await;
    fs::set_permissions(&directory, permissions).await.unwrap();
    result.unwrap();

    let destination = trash.join(name);
    assert_eq!(
        env.single_romfile().await.path,
        env.stored_path(&destination)
    );
    assert_eq!(
        fs::read(destination).await.unwrap(),
        fs::read(env.fixture_source(name)).await.unwrap()
    );
    assert!(!source.join(name).exists());
    assert_eq!(fs::read_to_string(note).await.unwrap(), "keep");
}
