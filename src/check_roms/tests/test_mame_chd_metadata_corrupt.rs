use crate::check_roms::check_chd;
use crate::database::find_roms_with_romfile_by_system_id;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given two games' disks, imported, the first's CHD since damaged in its
    // metadata, which the overall SHA-1 covers and the raw one does not
    let mut env = TestEnv::new().await;
    let damaged = "Test Game (USA, Europe) (ISO).chd";
    let good = "Test Game (USA, Europe) (Single Track).chd";
    let damaged_sha1 = chd_sha1(&env.fixture_source(damaged)).await;
    let good_sha1 = chd_sha1(&env.fixture_source(good)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("gamea", None, &[("diska", &damaged_sha1)]),
            ("gameb", None, &[("diskb", &good_sha1)]),
        ],
    )
    .await;
    let damaged_copy = env.fixture(damaged).await;
    let good_copy = env.fixture(good).await;
    env.import_roms(&[&damaged_copy, &good_copy]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let damaged_path = system_directory.join("gamea").join("diska.chd");
    let good_path = system_directory.join("gameb").join("diskb.chd");
    let mut data = tokio::fs::read(&damaged_path).await.unwrap();
    // flip the one byte of data the DVD metadata holds: past the 16 bytes its
    // entry starts with, at the offset byte 48 of the CHD's header gives
    let metadata_offset = u64::from_be_bytes(data[48..56].try_into().unwrap()) as usize;
    data[metadata_offset + 16] ^= 0xFF;
    tokio::fs::write(&damaged_path, &data).await.unwrap();
    let romfiles = env.romfiles().await;
    let romfile = romfiles
        .iter()
        .find(|romfile| romfile.path == env.stored_path(&damaged_path))
        .unwrap();
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    let disks: Vec<_> = roms
        .iter()
        .filter(|rom| rom.romfile_id == Some(romfile.id))
        .collect();

    // when
    let Ok(Err(error)) = check_chd(
        &mut env.connection,
        &env.progress_bar,
        &None,
        romfile,
        &disks,
    )
    .await
    else {
        panic!("the damaged CHD passed or was skipped");
    };

    // then it fails on the overall SHA-1, its hunks being what they were
    assert_eq!(error.to_string(), "CHD overall SHA1 mismatch");

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then it is in the trash, where its row says it is, and the later game's
    // CHD is checked
    assert!(!damaged_path.exists());
    assert!(good_path.is_file());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let trashed = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("diska.chd"))
        .unwrap();
    assert!(trashed.path.contains("/Trash/"));
    assert!(env.romfile_path(trashed).is_file());
    assert!(
        romfiles
            .iter()
            .any(|romfile| romfile.path == env.stored_path(&good_path))
    );
    let output = term.contents();
    assert!(
        output.contains("Integrity check failed for \"diska.chd\"")
            && output.contains("\"diskb.chd\" OK")
            && output.contains("1/2 files passed, 1 moved to trash"),
        "unexpected output:\n{output}"
    );
}
