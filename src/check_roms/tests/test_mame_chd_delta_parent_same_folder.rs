use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given
    let (mut env, _, _) = import_parent_and_delta_hd(DeltaSet::OneMachine, true).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when checking parent and child in the same folder
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then both pass and neither is trashed
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    for romfile in &romfiles {
        assert!(!romfile.path.contains("/Trash/"));
        assert!(env.romfile_path(romfile).is_file());
    }
    // the child was verified through its parent, not skipped for want of it
    assert!(
        term.contents().contains("\"child.chd\" OK")
            && !term.contents().contains("is not in the collection"),
        "unexpected output:\n{}",
        term.contents()
    );
}
