use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

const FIXTURE: &str = "Test Game (USA, Europe) (ISO).chd";

#[tokio::test]
async fn test() {
    // given a disk's CHD at its place, which the database does not know, and a
    // symlink to it in another directory
    let mut env = TestEnv::new().await;
    let sha1 = chd_sha1(&env.fixture_source(FIXTURE)).await;
    env.import_mame_disk_dat(
        "Test System (MAME DVD CHD)",
        &[("dvdgame", None, &[("dvddisk", &sha1)])],
    )
    .await;
    let system = env.system().await;
    let chd_path = env
        .system_directory(&system)
        .await
        .join("dvdgame")
        .join("dvddisk.chd");
    std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
    std::fs::copy(env.fixture_source(FIXTURE), &chd_path).unwrap();
    let links = env.tmp_directory.join("links");
    let link_path = links.join("dvddisk.chd");
    std::fs::create_dir(&links).unwrap();
    std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.import_roms(&[&links]).await;

    // then the symlink does not replace the file it leads to
    assert!(!chd_path.is_symlink());
    assert_eq!(
        std::fs::read(&chd_path).unwrap(),
        std::fs::read(env.fixture_source(FIXTURE)).unwrap()
    );
    assert_eq!(std::fs::read_link(&link_path).unwrap(), chd_path);
    assert!(env.romfiles().await.is_empty());
    assert!(env.roms_with_romfiles(&system).await.is_empty());
    assert!(
        term.contents().contains("is already there"),
        "missing message in output:\n{}",
        term.contents()
    );
}
