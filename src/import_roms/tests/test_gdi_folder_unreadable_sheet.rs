use super::*;
use crate::test_support::{DatGame, TestEnv, logiqx_dat, synthetic_bytes};

/// Imports the first of `games`, whose files are `sheet` and `track_names`, from a folder,
/// and checks that none of its files is left there.
async fn assert_imported(sheet: &[u8], track_names: [&str; 3], games: &[&str]) {
    // given
    let mut env = TestEnv::new().await;
    let tracks: Vec<[Vec<u8>; 3]> = (1..=games.len() as u8)
        .map(|seed| [1, 2, 3].map(|track| synthetic_bytes(16 * 2352, seed, track)))
        .collect();
    let files: Vec<[(&str, &[u8]); 4]> = tracks
        .iter()
        .map(|[track1, track2, track3]| {
            [
                ("disc.gdi", sheet),
                (track_names[0], track1),
                (track_names[1], track2),
                (track_names[2], track3),
            ]
        })
        .collect();
    let dat_games: Vec<DatGame<'_>> = games
        .iter()
        .zip(&files)
        .map(|(name, files)| (*name, files.as_slice()))
        .collect();
    let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
    std::fs::write(&dat_path, logiqx_dat("Sega - Dreamcast", &dat_games)).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let folder = env.tmp_directory.join("dump");
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in files[0] {
        std::fs::write(folder.join(name), data).unwrap();
    }

    // when
    env.run(&["import-roms", "-u", "first", folder.to_str().unwrap()])
        .await
        .unwrap();

    // then
    assert_eq!(file_names(&folder), Vec::<String>::new());
    assert_eq!(env.romfiles().await.len(), 4);
}

#[tokio::test]
async fn test_names_not_utf8() {
    assert_imported(
        b"3\n1 0 4 2352 \"Caf\xe9 1.bin\" 0\n2 450 0 2352 \"Caf\xe9 2.raw\" 0\n3 45000 4 2352 \"Caf\xe9 3.bin\" 0\n",
        ["Caf\u{e9} 1.bin", "Caf\u{e9} 2.raw", "Caf\u{e9} 3.bin"],
        &["Game A"],
    )
    .await;
}

#[tokio::test]
async fn test_unquoted_spaces() {
    assert_imported(
        b"3\n1 0 4 2352 track 01.bin 0\n2 450 0 2352 track 02.raw 0\n3 45000 4 2352 track 03.bin 0\n",
        ["track 01.bin", "track 02.raw", "track 03.bin"],
        &["Game A"],
    )
    .await;
}

#[tokio::test]
async fn test_five_fields_in_two_games() {
    assert_imported(
        b"3\n1 0 4 2352 track01.bin\n2 450 0 2352 track02.raw\n3 45000 4 2352 track03.bin\n",
        ["track01.bin", "track02.raw", "track03.bin"],
        &["Game A", "Game B"],
    )
    .await;
}

#[tokio::test]
async fn test_names_outside_the_folder_in_two_games() {
    assert_imported(
        b"3\n1 0 4 2352 ../track01.bin 0\n2 450 0 2352 ../track02.raw 0\n3 45000 4 2352 ../track03.bin 0\n",
        ["track01.bin", "track02.raw", "track03.bin"],
        &["Game A", "Game B"],
    )
    .await;
}
