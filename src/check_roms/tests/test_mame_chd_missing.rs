use crate::database::find_systems;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a disk's CHD, imported and since deleted, and a later system's
    let mut env = TestEnv::new().await;
    let missing = "Test Game (USA, Europe) (ISO).chd";
    let good = "Test Game (USA, Europe) (Single Track).chd";
    let missing_sha1 = chd_sha1(&env.fixture_source(missing)).await;
    let good_sha1 = chd_sha1(&env.fixture_source(good)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[("gamea", None, &[("diska", &missing_sha1)])],
    )
    .await;
    env.import_mame_disk_dat(
        "Test System Two (MAME)",
        &[("gameb", None, &[("diskb", &good_sha1)])],
    )
    .await;
    let missing_copy = env.fixture(missing).await;
    let good_copy = env.fixture(good).await;
    env.import_roms(&[&missing_copy, &good_copy]).await;
    let systems = find_systems(&mut env.connection).await;
    let [first, second] = systems.as_slice() else {
        panic!("expected two systems");
    };
    assert_eq!(first.name, "Test System (MAME)");
    let first_directory = env.system_directory(first).await;
    let missing_path = first_directory.join("gamea").join("diska.chd");
    let good_path = env
        .system_directory(second)
        .await
        .join("gameb")
        .join("diskb.chd");
    assert!(good_path.is_file());
    std::fs::remove_file(&missing_path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then it is skipped with a warning, its row still its disk's, and the
    // later system's CHD is checked
    assert!(!first_directory.join("Trash").exists());
    let romfiles = env.romfiles_of(first).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(env.romfile_path(&romfiles[0]), missing_path);
    let roms = env.roms_with_romfiles(first).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].romfile_id, Some(romfiles[0].id));
    assert!(good_path.is_file());
    let output = term.contents();
    assert!(
        output.contains("The file of \"diska.chd\" is missing, skipping it")
            && output.contains("0 files passed integrity check, 1 skipped")
            && output.contains("\"diskb.chd\" OK")
            && output.contains("All 1 files passed integrity check"),
        "unexpected output:\n{output}"
    );
}
