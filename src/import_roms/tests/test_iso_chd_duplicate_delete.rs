use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a Redump DVD CHD imported once
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let fixture = "Test Game (USA, Europe) (ISO).chd";
    let chd_path = env.fixture(fixture).await;
    env.import_roms(&[&chd_path]).await;
    let system = env.system().await;
    let romfile = env.single_romfile().await;

    // when a copy of it is imported again, deleting duplicates
    let duplicate_path = env.fixture(fixture).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-roms", "-d", duplicate_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the copy is deleted, and the imported file is still its game's
    assert!(!duplicate_path.exists());
    assert!(!env.rom_directory.join("Trash").exists());
    assert!(env.romfile_path(&romfile).is_file());
    let romfile_after = env.single_romfile().await;
    assert_eq!(
        (romfile_after.id, &romfile_after.path),
        (romfile.id, &romfile.path)
    );
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
    let output = term.contents();
    assert!(
        output.contains("Already imported") && !output.contains("No match"),
        "unexpected output:\n{output}"
    );
}
