use super::*;

#[tokio::test]
async fn test() {
    // given a CD that is both a Redump game and a software list's disk,
    // imported into the software list
    let fixture = "Test Game (USA, Europe) (Multiple Tracks).chd";
    let (mut env, softlist, redump) = import_redump_chd_as_disk(fixture, "cdrom").await;

    // when another copy is imported into whichever system it matches,
    // trashing duplicates
    let redump_copy = env.fixture(fixture).await;
    env.run(&["import-roms", "-t", redump_copy.to_str().unwrap()])
        .await
        .unwrap();

    // then it is the Redump game's, and nothing is trashed
    assert!(!redump_copy.exists());
    let redump_directory = env.system_directory(&redump).await;
    let redump_romfiles = env.romfiles_of(&redump).await;
    assert_eq!(redump_romfiles.len(), 1);
    assert_eq!(
        redump_romfiles[0].path,
        env.stored_path(&redump_directory.join("Test Game (USA, Europe) (CUE BIN).chd"))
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
