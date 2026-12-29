use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a DVD CHD whose image no imported DAT lists
    let mut env = TestEnv::with_dat("Test System (20261209) (HD).dat").await;
    let chd_path = env.fixture("Test Game (USA, Europe) (ISO).chd").await;
    let system = env.system().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when it is imported, trashing what matches nothing
    env.run(&["import-roms", "-t", chd_path.to_str().unwrap()])
        .await
        .unwrap();

    // then it is moved to Trash/Invalid, named after the first hash tried,
    // and reported once, though every hash was tried
    assert!(!chd_path.exists());
    assert!(env.roms_with_romfiles(&system).await.is_empty());
    let trashed_name =
        "Test Game (USA, Europe) (ISO) [sha1:762a227d4d157c20e671b53041741ba6c22c552b].chd";
    let trashed_path = env
        .rom_directory
        .join("Trash")
        .join("Invalid")
        .join(trashed_name);
    assert_eq!(
        env.single_romfile().await.path,
        env.stored_path(&trashed_path)
    );
    assert!(trashed_path.is_file());
    let output = term.contents();
    // for the file, then in the summary
    assert_eq!(
        output.matches("No match").count(),
        2,
        "unexpected output:\n{output}"
    );
}
