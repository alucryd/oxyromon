use super::*;
use crate::test_support::synthetic_bytes;

#[tokio::test]
async fn test() {
    // given a GDI set, and a file the database does not know where the update puts its track 1
    let (mut env, system_directory) = gdi_library(&[("Game A", 11)]).await;
    let other_file = synthetic_bytes(500, 5, 1);
    let taken_path = system_directory.join("Game A (USA)").join("track01.bin");
    std::fs::create_dir_all(taken_path.parent().unwrap()).unwrap();
    std::fs::write(&taken_path, &other_file).unwrap();
    let (dat_path, games) = write_gdi_dat(&env, "20260202", &[("Game A (USA)", 11)]);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then the track stays in its folder, without a romfile, and the rest of the set moves
    let mut set = gdi_files("Game A (USA)", &games[0]);
    let track01 = set.remove("Game A (USA)/track01.bin").unwrap();
    let mut files = set.clone();
    files.insert("Game A/track01.bin".to_owned(), track01.clone());
    files.insert(
        "Game A (USA)/track01.bin".to_owned(),
        rom_hashes(&other_file).3,
    );
    assert_eq!(files_on_disk(&system_directory), files);
    assert_eq!(files_in_database(&mut env).await, set);
    assert_eq!(env.romfiles().await.len(), 4);
    assert_eq!(
        completions(&mut env).await["Game A (USA)"],
        Completion::Partial as i64
    );
    assert_taken_places(
        &output,
        &system_directory,
        &[("Game A/track01.bin", "Game A (USA)/track01.bin")],
    );

    // when the file in its place is removed and the library imported
    std::fs::remove_file(&taken_path).unwrap();
    let library = env.rom_directory.clone();
    env.import_roms(&[&library]).await;

    // then the track completes the game
    set.insert("Game A (USA)/track01.bin".to_owned(), track01);
    assert_eq!(files_on_disk(&system_directory), set);
    assert_eq!(files_in_database(&mut env).await, set);
    assert_eq!(
        completions(&mut env).await["Game A (USA)"],
        Completion::Full as i64
    );
}
