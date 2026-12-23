use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a split set, and a symlink to nothing beside the clone's delta CHD,
    // where the CHD it reads from is looked for first
    let (mut env, parent_path, clone_path) =
        import_parent_and_delta_hd(DeltaSet::Split, true).await;
    std::os::unix::fs::symlink(
        env.tmp_directory.join("nothing.chd"),
        clone_path.with_file_name("stray.chd"),
    )
    .unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then both pass where they are
    assert!(
        term.contents()
            .contains("All 2 files passed integrity check"),
        "unexpected output:\n{}",
        term.contents()
    );
    assert!(parent_path.is_file());
    assert!(clone_path.is_file());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    assert!(
        romfiles
            .iter()
            .all(|romfile| !romfile.path.contains("/Trash/"))
    );
}
