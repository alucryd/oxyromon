use super::*;

#[tokio::test]
async fn test() {
    // given a GDI game two systems list, in the library of the first
    let (mut env, folder) = gdi_game_of_two_systems().await;
    let files = file_names(&folder);

    // when its folder there is imported for the second, whatever the database has
    env.run(&[
        "import-roms",
        "-f",
        "-s",
        "Dreamcast Two",
        folder.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the second gets its files
    assert!(!folder.exists());
    let game_directory = env.rom_directory.join("Dreamcast Two").join("Game A");
    assert_eq!(file_names(&game_directory), files);
}
