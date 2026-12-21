use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI set in its folder in the library, its sheet's name in another case than the
    // DAT's: on a case-insensitive filesystem, both names are the same file's
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    std::fs::rename(
        game_directory.join("disc.gdi"),
        game_directory.join("Disc.GDI"),
    )
    .unwrap();

    // when
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then the sheet takes the DAT's name, and the game is complete
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 5);
    assert_eq!(file_names(&game_directory), file_names(&folder));
}
