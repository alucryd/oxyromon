use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a game purged to the trash, its file now holding no ROM
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let system = env.system().await;
    env.run(&[
        "purge-games",
        "-s",
        &system.name,
        "-g",
        "Test Game (USA, Europe)",
    ])
    .await
    .unwrap();
    assert_eq!(find_romfiles_in_trash(&mut env.connection).await.len(), 1);

    // when
    env.run(&["purge-roms", "-o", "-y"]).await.unwrap();

    // then only emptying the trash deletes it
    assert!(find_orphan_romfiles(&mut env.connection).await.is_empty());
    let trash_directory = get_trash_directory(&mut env.connection, Some(&system))
        .await
        .unwrap();
    assert!(
        trash_directory
            .join("Test Game (USA, Europe).rom")
            .is_file()
    );
    assert_eq!(find_romfiles_in_trash(&mut env.connection).await.len(), 1);
}
