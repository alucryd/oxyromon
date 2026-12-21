use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};
use std::path::Path;

#[tokio::test]
async fn test() {
    // given two games' disks, imported, the first's CHD since replaced by a
    // symlink to itself
    let mut env = TestEnv::new().await;
    let looped = "Test Game (USA, Europe) (ISO).chd";
    let good = "Test Game (USA, Europe) (Single Track).chd";
    let looped_sha1 = chd_sha1(&env.fixture_source(looped)).await;
    let good_sha1 = chd_sha1(&env.fixture_source(good)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("gamea", None, &[("diska", &looped_sha1)]),
            ("gameb", None, &[("diskb", &good_sha1)]),
        ],
    )
    .await;
    let looped_copy = env.fixture(looped).await;
    let good_copy = env.fixture(good).await;
    env.import_roms(&[&looped_copy, &good_copy]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let link_path = system_directory.join("gamea").join("diska.chd");
    let good_path = system_directory.join("gameb").join("diskb.chd");
    assert!(link_path.is_file() && good_path.is_file());
    let mut paths: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths.sort();
    std::fs::remove_file(&link_path).unwrap();
    std::os::unix::fs::symlink("diska.chd", &link_path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the symlink is skipped with a warning giving the error, neither
    // failed nor moved, its row still its disk's, and the later game's CHD is
    // checked
    assert_eq!(
        std::fs::read_link(&link_path).unwrap(),
        Path::new("diska.chd")
    );
    assert!(good_path.is_file());
    assert!(!system_directory.join("Trash").exists());
    let mut paths_after: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths_after.sort();
    assert_eq!(paths_after, paths);
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
    let output = term.contents();
    assert!(
        output.contains("The file of \"diska.chd\" cannot be read (")
            && output.contains("\"diskb.chd\" OK")
            && output.contains("1 files passed integrity check, 1 skipped"),
        "unexpected output:\n{output}"
    );
}
