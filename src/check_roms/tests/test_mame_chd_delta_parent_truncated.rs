use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a split set whose parent's CHD is cut short, past its header,
    // before its map
    let (mut env, parent_path, clone_path) =
        import_parent_and_delta_hd(DeltaSet::Split, true).await;
    let clone_data = tokio::fs::read(&clone_path).await.unwrap();
    env.truncate(&parent_path, 128).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the parent is trashed, and the clone, which cannot be read without
    // it, is skipped with a warning and left as it is
    let romfiles = env.romfiles().await;
    let parent = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("parentdisk.chd"))
        .unwrap();
    assert!(parent.path.contains("/Trash/"));
    assert!(env.romfile_path(parent).is_file());
    assert!(!parent_path.exists());
    let clone = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("clonedisk.chd"))
        .unwrap();
    assert_eq!(clone.path, env.stored_path(&clone_path));
    assert_eq!(tokio::fs::read(&clone_path).await.unwrap(), clone_data);
    assert!(
        term.contents()
            .contains("\"clonedisk.chd\" cannot be verified as its parent CHD is missing, cannot be read or failed its check"),
        "missing warning in output:\n{}",
        term.contents()
    );
}
