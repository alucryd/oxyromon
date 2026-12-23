use super::*;
use crate::test_support::write_zip;

/// Imports with `flag` the ZIP of a game that has one of its files already: checks that it gets
/// the others, and that the ZIP stays.
async fn assert_others_imported(flag: &str) {
    // given
    let files: [(&str, &[u8]); 3] = [("1.rom", b"one"), ("2.rom", b"two"), ("3.rom", b"three")];
    let mut env = library_with_files(&[("Game", &files)], &files[1..2]).await;
    let zip_path = env.tmp_directory.join("Game.zip");
    write_zip(&zip_path, &files, zip::CompressionMethod::Stored);

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        flag,
        zip_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(zip_path.is_file());
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for (name, data) in files {
        assert_eq!(std::fs::read(system_directory.join(name)).unwrap(), data);
    }
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 3);
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 2);
}

#[tokio::test]
async fn test_trash() {
    assert_others_imported("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_others_imported("-d").await;
}
