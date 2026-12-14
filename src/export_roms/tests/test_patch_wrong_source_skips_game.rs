use super::patch_support::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(PATCHES_DAT).await;
    let (system, rom_id) = import_rom(&mut env).await;
    // the second BPS checks for the original, but gets the first's output
    // a patch of the same name would replace the first
    for name in ["first.bps", "second.bps"] {
        let bps = env.tmp_directory.join(name);
        std::fs::copy(env.fixture_source(BPS), &bps).unwrap();
        import_patch(&mut env, rom_id, &bps).await;
    }
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    let zip = export(&mut env, &system, "ZIP", "zip").await;
    let original = export(&mut env, &system, "ORIGINAL", "original").await;

    // nothing rather than a file that looks patched and is not
    assert_eq!(std::fs::read_dir(&zip).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&original).unwrap().count(), 0);
    assert!(
        term.contents().contains("Failed to patch"),
        "{}",
        term.contents()
    );
}
