use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a split set: the clone's delta CHD in its own folder, the CHD it
    // reads from in its parent's
    let (mut env, parent_path, clone_path) =
        import_parent_and_delta_hd(DeltaSet::Split, true).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(parent_path.is_file());
    assert!(clone_path.is_file());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    for romfile in &romfiles {
        assert!(!romfile.path.contains("/Trash/"));
        assert!(env.romfile_path(romfile).is_file());
    }
    assert!(parent_path.is_file());
    assert!(clone_path.is_file());
    assert!(!system_directory.join("Trash").exists());
    // the clone was verified through its parent, not skipped for want of it
    assert!(
        term.contents().contains("\"clonedisk.chd\" OK")
            && !term.contents().contains("is not in the collection"),
        "unexpected output:\n{}",
        term.contents()
    );
}
