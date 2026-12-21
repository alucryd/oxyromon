use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a game of two discs in a playlist, converted to CHD with
    // CHD_PARENTS, the second disc a delta of the first, whose CHD is cut short
    // past its header, before its map
    let mut env = TestEnv::with_dat("Test System (20230105) (Multiple Discs).dat").await;
    let system = env.system().await;
    for i in 1..=2 {
        let romfile_path = env
            .fixture(&format!("Test Game (USA, Europe) (Disc {i}).iso"))
            .await;
        env.import_roms(&[&romfile_path]).await;
    }
    env.run(&["generate-playlists", "-a"]).await.unwrap();
    env.set_bool("CHD_PARENTS", true, system.id).await;
    env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();

    let romfiles = env.romfiles().await;
    let parent = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("(Disc 1).chd"))
        .unwrap()
        .clone();
    let delta = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("(Disc 2).chd"))
        .unwrap()
        .clone();
    assert_eq!(delta.parent_id, Some(parent.id));
    let parent_path = env.romfile_path(&parent);
    let delta_path = env.romfile_path(&delta);
    let delta_data = tokio::fs::read(&delta_path).await.unwrap();
    env.truncate(&parent_path, 128).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the parent is trashed, and the delta, which cannot be read without
    // it, is skipped with a warning and left as it is
    let romfiles = env.romfiles().await;
    let parent_after = romfiles
        .iter()
        .find(|romfile| romfile.id == parent.id)
        .unwrap();
    assert!(parent_after.path.contains("/Trash/"));
    assert!(env.romfile_path(parent_after).is_file());
    assert!(!parent_path.exists());
    let delta_after = romfiles
        .iter()
        .find(|romfile| romfile.id == delta.id)
        .unwrap();
    assert_eq!(delta_after.path, delta.path);
    assert_eq!(tokio::fs::read(&delta_path).await.unwrap(), delta_data);
    assert!(
        term.contents().contains(
            "\"Test Game (USA, Europe) (Disc 2).chd\" cannot be verified as its parent CHD is missing, cannot be read or failed its check"
        ),
        "missing warning in output:\n{}",
        term.contents()
    );
    assert!(
        term.contents()
            .contains("0/1 files passed, 1 moved to trash, 1 skipped"),
        "missing summary in output:\n{}",
        term.contents()
    );
}
