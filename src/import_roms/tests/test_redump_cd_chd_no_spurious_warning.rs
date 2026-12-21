use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;

    // when
    env.import_roms(&[&chd_path]).await;

    // then
    let romfile = env.single_romfile().await;
    assert_eq!(
        romfile.path,
        system_directory
            .join("Test Game (USA, Europe) (CUE BIN).chd")
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .as_os_str()
            .to_str()
            .unwrap(),
    );
    assert!(env.romfile_path(&romfile).is_file());
    assert!(
        !term.contents().contains("No match"),
        "unexpected warning in output:\n{}",
        term.contents()
    );
}
