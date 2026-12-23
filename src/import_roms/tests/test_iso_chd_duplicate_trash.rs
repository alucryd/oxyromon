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

    // when a copy of it is imported again, trashing duplicates
    let duplicate_path = env.fixture(fixture).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-roms", "-t", duplicate_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the copy is moved to Trash/Duplicate, named after the hash its
    // image was matched by, and the imported file is still its game's
    assert!(!duplicate_path.exists());
    assert!(env.romfile_path(&romfile).is_file());
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let kept = romfiles.iter().find(|kept| kept.id == romfile.id).unwrap();
    assert_eq!(kept.path, romfile.path);
    let trashed = romfiles
        .iter()
        .find(|trashed| trashed.id != romfile.id)
        .unwrap();
    let trashed_name =
        "Test Game (USA, Europe) (ISO) [sha1:762a227d4d157c20e671b53041741ba6c22c552b].chd";
    let trashed_path = env
        .rom_directory
        .join("Trash")
        .join("Duplicate")
        .join(trashed_name);
    assert_eq!(trashed.path, env.stored_path(&trashed_path));
    assert!(trashed_path.is_file());
    let output = term.contents();
    assert!(
        output.contains("Already imported") && !output.contains("No match"),
        "unexpected output:\n{output}"
    );
}
