use super::*;
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given a DVD that is both a Redump game and a software list's disk,
    // imported into the software list
    let fixture = "Test Game (USA, Europe) (ISO).chd";
    let (mut env, softlist, redump) = import_redump_chd_as_disk(fixture, "dvdrom").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when another copy is imported into whichever system it matches,
    // trashing duplicates
    let redump_copy = env.fixture(fixture).await;
    env.run(&["import-roms", "-t", redump_copy.to_str().unwrap()])
        .await
        .unwrap();

    // then it is the Redump game's, matched by the data SHA-1 its header
    // holds without extracting it, and nothing is trashed
    assert!(
        !term.contents().contains("Extracting"),
        "unexpected output:\n{}",
        term.contents()
    );
    assert!(!redump_copy.exists());
    let redump_directory = env.system_directory(&redump).await;
    let redump_romfiles = env.romfiles_of(&redump).await;
    assert_eq!(redump_romfiles.len(), 1);
    assert_eq!(
        redump_romfiles[0].path,
        env.stored_path(&redump_directory.join("Test Game (USA, Europe) (ISO).chd"))
    );
    assert!(env.romfile_path(&redump_romfiles[0]).is_file());
    let softlist_directory = env.system_directory(&softlist).await;
    let softlist_romfiles = env.romfiles_of(&softlist).await;
    assert_eq!(softlist_romfiles.len(), 1);
    assert_eq!(
        softlist_romfiles[0].path,
        env.stored_path(&softlist_directory.join("xgame.chd"))
    );
    assert!(
        env.romfiles()
            .await
            .iter()
            .all(|romfile| !romfile.path.contains("Trash"))
    );
}
