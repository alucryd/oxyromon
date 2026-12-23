use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given two games' disks, the first's CHD a symlink at its place to a file
    // kept outside the library, imported, and that file since deleted
    let mut env = TestEnv::new().await;
    let linked = "Test Game (USA, Europe) (ISO).chd";
    let good = "Test Game (USA, Europe) (Single Track).chd";
    let linked_sha1 = chd_sha1(&env.fixture_source(linked)).await;
    let good_sha1 = chd_sha1(&env.fixture_source(good)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("gamea", None, &[("diska", &linked_sha1)]),
            ("gameb", None, &[("diskb", &good_sha1)]),
        ],
    )
    .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let store = env.sibling_directory("store");
    let target = env.fixture_into(&store, linked).await;
    let link_path = system_directory.join("gamea").join("diska.chd");
    std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &link_path).unwrap();
    let good_copy = env.fixture(good).await;
    env.import_roms(&[&system_directory, &good_copy]).await;
    let good_path = system_directory.join("gameb").join("diskb.chd");
    let mut paths: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths.sort();
    assert_eq!(
        paths,
        [env.stored_path(&link_path), env.stored_path(&good_path)]
    );
    std::fs::remove_file(&target).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the symlink is skipped with a warning, neither failed nor moved, its
    // row still its disk's, and the other game's CHD is checked
    assert_eq!(std::fs::read_link(&link_path).unwrap(), target);
    assert!(good_path.is_file());
    assert!(!system_directory.join("Trash").exists());
    let mut paths_after: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths_after.sort();
    assert_eq!(paths_after, paths);
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
    let output = term.contents();
    assert!(
        output.contains("The file of \"diska.chd\" is missing, skipping it")
            && output.contains("\"diskb.chd\" OK")
            && output.contains("1 files passed integrity check, 1 skipped"),
        "unexpected output:\n{output}"
    );
}
