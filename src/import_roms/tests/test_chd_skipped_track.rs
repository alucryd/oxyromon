use super::*;

/// Imports with `flag` a CHD whose first track two games list, which is skipped, and whose second
/// none does: checks that the CHD stays.
async fn assert_chd_kept(flag: &str) {
    // given
    let track = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/Test Game (USA, Europe) (CUE BIN) (Track 01).bin"),
    )
    .unwrap();
    let mut env = library_with_files(
        &[
            ("Game A", &[("a.bin", track.as_slice())]),
            ("Game B", &[("b.bin", track.as_slice())]),
        ],
        &[],
    )
    .await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        flag,
        chd_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(chd_path.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await, 0);
}

#[tokio::test]
async fn test_trash() {
    assert_chd_kept("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_chd_kept("-d").await;
}

#[tokio::test]
async fn test_after_an_unknown_one() {
    // given a CHD whose first track no DAT lists, and whose second two games list
    let track = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/Test Game (USA, Europe) (CUE BIN) (Track 02).bin"),
    )
    .unwrap();
    let roms = [("2.bin", track.as_slice())];
    let mut env = library_with_files(&[("Game A", &roms), ("Game B", &roms)], &[]).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;

    // when
    let output = import_with_output(&mut env, &["-u", "skip", "-d"], &chd_path).await;

    // then
    assert!(output.contains("Multiple matches, skipping"), "{output}");
    assert!(chd_path.is_file(), "{output}");
}
