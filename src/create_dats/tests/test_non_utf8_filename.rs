use super::*;
use crate::database::*;
use crate::test_support::TestEnv;

/// A file whose name is not valid UTF-8 cannot be written to the DAT, where
/// it would name a different file: it is skipped with a warning, and the
/// rest of the directory is still described.
#[cfg(unix)]
#[tokio::test]
async fn test() {
    use std::os::unix::ffi::OsStrExt;

    // given: one named file the DAT can describe and one it cannot
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    tokio::fs::create_dir(&system_directory).await.unwrap();
    env.fixture_into(&system_directory, "Test Game (USA, Europe).rom")
        .await;
    let bad_name = std::ffi::OsStr::from_bytes(b"\xff\xfe.rom");
    let bad_path = system_directory.join(bad_name);
    tokio::fs::write(&bad_path, b"bytes").await.unwrap();

    let dat_directory = env.tmp_directory.join("DAT");
    let dat_path = dat_directory.join("Test System (42).dat");

    // when: the scan completes instead of aborting
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &system_directory,
        Some(&dat_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
    )
    .await
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    // then: only the valid file is in the DAT, and the invalid one is untouched
    let systems = find_systems(&mut env.connection).await;
    assert_eq!(systems.len(), 1);
    let games = find_games_by_system_id(&mut env.connection, systems[0].id).await;
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Test Game (USA, Europe)");
    assert!(bad_path.exists(), "the skipped file is left where it is");
}
