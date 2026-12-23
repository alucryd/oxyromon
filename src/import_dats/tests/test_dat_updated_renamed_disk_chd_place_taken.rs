use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a MAME disk's CHD, imported, and a file the database does not know
    // at the place the disk takes once its game is renamed
    let mut env = TestEnv::new().await;
    let source = env.fixture_source("Test Game (USA, Europe) (ISO).chd");
    let unknown = env.fixture_source("Test Game (USA, Europe) (Single Track).chd");
    let sha1 = chd_sha1(&source).await;
    let disks = [("disk", sha1.as_str())];
    env.import_mame_disk_dat("Test System (MAME CHD)", &[("gamea", None, &disks)])
        .await;
    let copy = env.fixture("Test Game (USA, Europe) (ISO).chd").await;
    env.import_roms(&[&copy]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let chd_path = system_directory.join("gamea").join("disk.chd");
    assert!(chd_path.is_file());
    let taken_path = system_directory.join("gamenew").join("disk.chd");
    std::fs::create_dir_all(taken_path.parent().unwrap()).unwrap();
    std::fs::copy(&unknown, &taken_path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when an update renames the game
    env.update_mame_disk_dat("Test System (MAME CHD)", &[("gamenew", None, &disks)])
        .await;

    // then the unknown file is not replaced, and the CHD is kept too, in the
    // system's Trash, the output saying so
    assert_eq!(
        std::fs::read(&taken_path).unwrap(),
        std::fs::read(&unknown).unwrap()
    );
    let trashed_path = system_directory.join("Trash").join("disk.chd");
    assert!(!chd_path.exists());
    assert_eq!(
        std::fs::read(&trashed_path).unwrap(),
        std::fs::read(&source).unwrap()
    );
    let romfile = env.single_romfile().await;
    assert_eq!(env.romfile_path(&romfile), trashed_path);
    assert!(env.roms_with_romfiles(&system).await.is_empty());
    let output = term.contents();
    assert!(
        output.contains("is already there, not replacing it with") && !output.contains("leaving"),
        "unexpected output:\n{output}"
    );
}
