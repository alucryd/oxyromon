use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a split set whose clone's delta CHD is damaged, yet still opens:
    // the raw SHA-1 in its header no longer matches its data
    let (mut env, parent_path, clone_path) =
        import_parent_and_delta_hd(DeltaSet::Split, true).await;
    let parent_data = tokio::fs::read(&parent_path).await.unwrap();
    let mut clone_data = tokio::fs::read(&clone_path).await.unwrap();
    clone_data[64..84]
        .iter_mut()
        .for_each(|byte| *byte = !*byte);
    tokio::fs::write(&clone_path, &clone_data).await.unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the clone fails on its own and is trashed, the parent stays
    let romfiles = env.romfiles().await;
    let clone = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("clonedisk.chd"))
        .unwrap();
    assert!(clone.path.contains("/Trash/"));
    assert!(env.romfile_path(clone).is_file());
    assert!(!clone_path.exists());
    let parent = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("parentdisk.chd"))
        .unwrap();
    assert_eq!(parent.path, env.stored_path(&parent_path));
    assert_eq!(tokio::fs::read(&parent_path).await.unwrap(), parent_data);
    assert!(
        term.contents()
            .contains("Integrity check failed for \"clonedisk.chd\""),
        "missing error in output:\n{}",
        term.contents()
    );
}
