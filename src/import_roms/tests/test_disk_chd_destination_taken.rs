use super::*;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a disk whose place in its system is held by a file the database
    // does not know
    let mut env = TestEnv::new().await;
    let fixture = "Test Game (USA, Europe) (Single Track).chd";
    let sha1 = chd_sha1(&env.fixture_source(fixture)).await;
    env.import_game_disk_dat(
        "Test System (Software List)",
        &[("gamea", None, &[("cdrom", &sha1)])],
    )
    .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    tokio::fs::create_dir_all(&system_directory).await.unwrap();
    let taken_path = system_directory.join("gamea.chd");
    let other_source = env.fixture_source("Test Game (USA, Europe) (ISO).chd");
    tokio::fs::copy(&other_source, &taken_path).await.unwrap();
    let chd_path = env.fixture(fixture).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.import_roms(&[&chd_path]).await;

    // then both files stay where they are and the disk is not linked
    assert!(chd_path.is_file());
    assert_eq!(
        tokio::fs::read(&taken_path).await.unwrap(),
        tokio::fs::read(&other_source).await.unwrap()
    );
    assert!(
        find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty()
    );
    assert!(env.romfiles().await.is_empty());
    assert!(
        term.contents().contains("is already there"),
        "missing message in output:\n{}",
        term.contents()
    );
}
