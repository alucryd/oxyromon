use super::*;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a MAME CD CHD and its clone's delta CHD imported once
    let mut env = TestEnv::new().await;
    let (parent_chd, clone_chd) = create_parent_and_delta_cd(&env);
    let parent_sha1 = chd_sha1(&parent_chd).await;
    let clone_sha1 = chd_sha1(&clone_chd).await;
    env.import_mame_disk_dat(
        "Test System (MAME CD CHD)",
        &[
            ("parent", None, &[("parentdisk", &parent_sha1)]),
            ("clone", Some("parent"), &[("clonedisk", &clone_sha1)]),
        ],
    )
    .await;
    let copy_directory = env.tmp_directory.join("copy");
    std::fs::create_dir(&copy_directory).unwrap();
    let copy_path = copy_directory.join("clone.chd");
    std::fs::copy(&clone_chd, &copy_path).unwrap();
    env.import_roms(&[&parent_chd, &clone_chd]).await;
    let imported = env.romfiles().await;
    assert_eq!(imported.len(), 2);

    // when a copy of the clone's, away from its parent's, is imported again,
    // trashing duplicates
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-roms", "-t", copy_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the copy is moved to Trash/Duplicate, unread, and the imported
    // CHDs stay
    assert!(!copy_path.exists());
    for romfile in &imported {
        assert!(env.romfile_path(romfile).is_file());
    }
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 3);
    let trashed = romfiles
        .iter()
        .find(|romfile| imported.iter().all(|imported| imported.id != romfile.id))
        .unwrap();
    let trashed_path = Path::new(&trashed.path);
    assert!(
        trashed_path
            .components()
            .any(|component| component.as_os_str() == "Trash")
            && trashed_path
                .components()
                .any(|component| component.as_os_str() == "Duplicate")
    );
    assert!(env.romfile_path(trashed).is_file());
    let output = term.contents();
    assert!(
        output.contains("Already imported") && !output.contains("Extracting"),
        "unexpected output:\n{output}"
    );
}
