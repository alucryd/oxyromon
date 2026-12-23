use super::{DeltaSet, import_parent_and_delta_hd};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a split set whose disks no longer have the SHA-1s of their CHDs, as
    // a DAT update listing new dumps of both leaves them: no disk has the SHA-1
    // of the CHD the clone's delta reads from either
    let (mut env, _, clone_path) = import_parent_and_delta_hd(DeltaSet::Split, true).await;
    sqlx::query("UPDATE roms SET sha1 = ?")
        .bind("0".repeat(40))
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the clone fails as any CHD of another SHA-1 does, rather than being
    // skipped for want of its parent
    assert!(
        term.contents()
            .contains("Integrity check failed for \"clonedisk.chd\"")
            && !term.contents().contains("is not in the collection"),
        "unexpected output:\n{}",
        term.contents()
    );
    assert!(!clone_path.exists());
    let romfiles = env.romfiles().await;
    let clone = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("clonedisk.chd"))
        .unwrap();
    assert!(clone.path.contains("/Trash/"));
    assert!(env.romfile_path(clone).is_file());
}
