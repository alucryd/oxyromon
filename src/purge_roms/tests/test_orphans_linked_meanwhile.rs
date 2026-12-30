use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given two orphans, listed
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let names = ["Test Game (Asia).rom", "Test Game (Japan).rom"];
    for name in names {
        let path = env.fixture(name).await;
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    for rom in env.roms_with_romfiles(&system).await {
        update_rom_romfile(&mut env.connection, rom.id, None).await;
    }
    let romfiles = find_orphan_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 2);

    // when another run imports the first game before the prompt is answered
    let path = env.fixture(names[0]).await;
    env.import_roms(&[&path]).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    purge_romfiles(
        &mut env.connection,
        &progress_bar,
        &mut Purge::new(true, None),
        "orphan",
        romfiles,
    )
    .await
    .unwrap();

    // then the game keeps its file, and the other orphan goes
    let romfile = env.single_romfile().await;
    assert!(env.romfile_path(&romfile).is_file());
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].name, names[0]);
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
    let directory = env.system_directory(&system).await;
    assert!(!directory.join(names[1]).exists());
    let output = term.contents();
    assert!(output.contains("keeping it"), "{output}");
    assert!(output.contains("Deleted 1 orphan"), "{output}");
}
