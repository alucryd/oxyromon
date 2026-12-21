use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn test() {
    // given two games' disks, imported, the first's CHD sound and since left
    // without read permission
    let mut env = TestEnv::new().await;
    let unreadable = "Test Game (USA, Europe) (ISO).chd";
    let good = "Test Game (USA, Europe) (Single Track).chd";
    let unreadable_sha1 = chd_sha1(&env.fixture_source(unreadable)).await;
    let good_sha1 = chd_sha1(&env.fixture_source(good)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("gamea", None, &[("diska", &unreadable_sha1)]),
            ("gameb", None, &[("diskb", &good_sha1)]),
        ],
    )
    .await;
    let unreadable_copy = env.fixture(unreadable).await;
    let good_copy = env.fixture(good).await;
    env.import_roms(&[&unreadable_copy, &good_copy]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let unreadable_path = system_directory.join("gamea").join("diska.chd");
    let good_path = system_directory.join("gameb").join("diskb.chd");
    assert!(unreadable_path.is_file() && good_path.is_file());
    let mut paths: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths.sort();
    let data = std::fs::read(&unreadable_path).unwrap();
    std::fs::set_permissions(&unreadable_path, Permissions::from_mode(0o000)).unwrap();
    // a superuser reads it all the same: there is nothing to test
    if std::fs::File::open(&unreadable_path).is_ok() {
        std::fs::set_permissions(&unreadable_path, Permissions::from_mode(0o644)).unwrap();
        return;
    }
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when, the permission given back wherever the file is by then
    let result = env.run(&["check-roms", "-a"]).await;
    for romfile in env.romfiles().await {
        std::fs::set_permissions(env.romfile_path(&romfile), Permissions::from_mode(0o644))
            .unwrap();
    }
    result.unwrap();

    // then it is skipped with a warning giving the error, neither failed nor
    // moved, its row still its disk's, and the later game's CHD is checked
    assert_eq!(std::fs::read(&unreadable_path).unwrap(), data);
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
