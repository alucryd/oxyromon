use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given the CD CHD imported once
    let mut env = TestEnv::new().await;
    let system = import_mame_cd_dat(&mut env).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    env.import_roms(&[&chd_path]).await;
    let romfile = env.single_romfile().await;

    // when re-importing the same CD CHD with trash enabled
    let duplicate_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let result = import_chd(
        &mut env.connection,
        &env.progress_bar,
        &Some(&system),
        &HashSet::new(),
        CommonRomfile::from_path(&duplicate_path).unwrap(),
        true,
        false,
        UnattendedMode::Skip,
    )
    .await
    .unwrap();

    // then duplicate is moved to Trash/Duplicate and the imported romfile remains intact
    assert_eq!(result, None);
    assert!(!duplicate_path.exists());
    assert!(env.romfile_path(&romfile).is_file());
    let roms_after = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms_after.len(), 1);
    assert_eq!(roms_after[0].romfile_id, Some(romfile.id));
    let romfiles_after = find_romfiles(&mut env.connection).await;
    let non_trash: Vec<_> = romfiles_after
        .iter()
        .filter(|rf| {
            !Path::new(&rf.path)
                .components()
                .any(|c| c.as_os_str() == "Trash")
        })
        .collect();
    assert_eq!(non_trash.len(), 1);
    assert_eq!(non_trash[0].id, romfile.id);
    let trashed_duplicates: Vec<_> = romfiles_after
        .iter()
        .filter(|rf| {
            let path = Path::new(&rf.path);
            path.components().any(|c| c.as_os_str() == "Trash")
                && path.components().any(|c| c.as_os_str() == "Duplicate")
        })
        .collect();
    assert_eq!(trashed_duplicates.len(), 1);
    assert!(env.romfile_path(trashed_duplicates[0]).is_file());
    // reported as the duplicate it is, not as a CD no DAT lists
    assert!(
        term.contents().contains("Already imported") && !term.contents().contains("No match"),
        "unexpected output:\n{}",
        term.contents()
    );
}
