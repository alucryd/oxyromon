use super::*;

/// A game of a merged set is not recompressed: the new ZIP would hold its ROMs
/// alone, in place of the one the games share.
#[tokio::test]
async fn test() {
    for check in [&[][..], &["--no-check"]] {
        // given
        let (mut env, directory) = merged_set(&MERGED_ZIP).await;
        let zip_path = directory.join("parent.zip");
        let bytes = std::fs::read(&zip_path).unwrap();
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        let args = [&["convert-roms", "-f", "ZIP", "-a", "-r"], check].concat();
        env.run(&args).await.unwrap();

        // then
        let output = term.contents();
        assert!(
            output.contains("Converting \"clone_sub\" to ZIP"),
            "{output}"
        );
        assert_eq!(std::fs::read(&zip_path).unwrap(), bytes);
        assert_roms_kept(&mut env, &MERGED_SET_ROMS).await;
    }
}

#[tokio::test]
async fn test_already_in_the_format() {
    // given
    let (mut env, directory) = merged_set(&MERGED_ZIP).await;
    let files = snapshot(&directory);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then
    let output = term.contents();
    assert!(!output.contains("would lose"), "{output}");
    assert_eq!(snapshot(&directory), files);
}

/// The last game left in the ZIP of a merged set is alone in it: its ROM is
/// told from the converted parent's of the same name.
#[tokio::test]
async fn test_last_game() {
    // given
    let (mut env, directory) = merged_set(&MERGED_ZIP).await;
    for game in ["parent", "clone_shared"] {
        env.run(&["convert-roms", "-f", "ORIGINAL", "-a", "-g", game])
            .await
            .unwrap();
    }

    // when
    env.run(&[
        "convert-roms",
        "-f",
        "ZIP",
        "-a",
        "-r",
        "-g",
        "clone_sub",
        "--no-check",
    ])
    .await
    .unwrap();

    // then
    assert_eq!(zip_manifest(&directory.join("parent.zip")).len(), 2);
    assert_roms_kept(&mut env, &MERGED_SET_ROMS).await;
}
