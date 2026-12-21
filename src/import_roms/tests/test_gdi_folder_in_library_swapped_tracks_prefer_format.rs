use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI set in its folder in the library, two tracks under each other's names, whose
    // system prefers ZIP
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    swap_data_tracks(&folder, &game_directory);
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;
    let library = env.rom_directory.to_str().unwrap().to_owned();

    // when
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then the sheet is packed with the rest, away from the two tracks
    assert_eq!(file_names(&game_directory), ["track01.bin", "track03.bin"]);
    let archived = romfiles_on_disk(&mut env).await;
    assert_eq!(archived.len(), 1);

    // when the library is imported again
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then the tracks, one by one now, do not replace each other either
    assert_data_tracks_swapped(&folder, &game_directory);
    assert_eq!(romfiles_on_disk(&mut env).await, archived);
}
