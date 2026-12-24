use super::*;

#[tokio::test]
async fn test() {
    // given a CHD whose first track no DAT lists, and whose second the library lacks
    let track = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/Test Game (USA, Europe) (CUE BIN) (Track 02).bin"),
    )
    .unwrap();
    let mut env = library_with_files(&[("Game", &[("2.bin", track.as_slice())])], &[]).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        "-d",
        chd_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the second track, matched last, does not make up for the first
    assert!(!chd_path.exists());
    assert!(env.romfiles().await.is_empty());
}
