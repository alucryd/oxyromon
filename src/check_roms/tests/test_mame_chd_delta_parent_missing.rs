use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a clone's delta CHD whose parent's CHD is in no system
    let (mut env, _, _) = import_parent_and_delta_hd(DeltaSet::Split, false).await;

    let romfile = env.single_romfile().await;
    let clone_path = env.romfile_path(&romfile);
    let clone_data = tokio::fs::read(&clone_path).await.unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then it is skipped with a warning, neither failed nor moved
    let romfile_after = env.single_romfile().await;
    assert_eq!(romfile_after.path, romfile.path);
    assert!(!romfile_after.path.contains("/Trash/"));
    assert_eq!(tokio::fs::read(&clone_path).await.unwrap(), clone_data);
    assert!(
        term.contents()
            .contains("The parent CHD of \"clonedisk.chd\" is not in the collection"),
        "missing warning in output:\n{}",
        term.contents()
    );
    assert!(
        term.contents()
            .contains("0 files passed integrity check, 1 skipped"),
        "missing summary in output:\n{}",
        term.contents()
    );
}
