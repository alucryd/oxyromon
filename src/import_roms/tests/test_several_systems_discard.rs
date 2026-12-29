use super::*;
use crate::test_support::TestEnv;

const FIRST: (&str, &[u8]) = ("first.rom", b"of the first system");
const SECOND: (&str, &[u8]) = ("second.rom", b"of the second system");
const AMBIGUOUS: (&str, &[u8]) = ("twin.rom", b"in two games");
const UNKNOWN: (&str, &[u8]) = ("unknown.rom", b"in no game");

/// Two systems, searched in this order: the second also has two games of the
/// same ROM.
async fn two_systems() -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat("System 1", "1", &[("First", &[FIRST])])
        .await;
    env.import_games_dat(
        "System 2",
        "1",
        &[
            ("Second", &[SECOND]),
            ("Twin A", &[AMBIGUOUS]),
            ("Twin B", &[AMBIGUOUS]),
        ],
    )
    .await;
    env
}

/// Writes `files` to a folder of their own.
fn write_inbox(env: &TestEnv, files: &[(&str, &[u8])]) -> PathBuf {
    let inbox = env.tmp_directory.join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    for (name, data) in files {
        std::fs::write(inbox.join(name), data).unwrap();
    }
    inbox
}

async fn import(env: &mut TestEnv, flag: &str, path: &Path) {
    env.run(&[
        "import-roms",
        "--system",
        "System %",
        "--unattended",
        "skip",
        flag,
        path.to_str().unwrap(),
    ])
    .await
    .unwrap();
}

/// A miss in one system and a match in the other, in both orders, imports the
/// file, given alone or in a folder. Only what neither knows is deleted.
#[tokio::test]
async fn test_miss_and_match() {
    // given
    let mut env = two_systems().await;
    let inbox = write_inbox(&env, &[SECOND, UNKNOWN]);
    let first_path = env.tmp_directory.join(FIRST.0);
    std::fs::write(&first_path, FIRST.1).unwrap();

    // when
    import(&mut env, "--delete", &inbox).await;
    import(&mut env, "--delete", &first_path).await;

    // then
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
    assert!(!inbox.join(UNKNOWN.0).exists());
}

/// A copy of an imported file that the other system does not know is a
/// duplicate, in both orders.
#[tokio::test]
async fn test_duplicates() {
    // given
    let mut env = two_systems().await;
    let inbox = write_inbox(&env, &[FIRST, SECOND]);
    import(&mut env, "--trash", &inbox).await;
    write_inbox(&env, &[FIRST, SECOND]);

    // when
    import(&mut env, "--trash", &inbox).await;

    // then
    assert_eq!(std::fs::read_dir(&inbox).unwrap().count(), 0);
    let trash = env.rom_directory.join("Trash").join("Duplicate");
    assert_eq!(std::fs::read_dir(trash).unwrap().count(), 2);
    assert_eq!(romfiles_on_disk(&mut env).await, 4);
}

/// A file one system can't decide on, or that can't be read, stays, although
/// the other system has no use for it.
#[tokio::test]
async fn test_undecided() {
    // given
    let mut env = two_systems().await;
    let broken: (&str, &[u8]) = ("broken.zip", b"PK\x03\x04 cut short");
    let inbox = write_inbox(&env, &[AMBIGUOUS, broken]);

    // when
    import(&mut env, "--delete", &inbox).await;

    // then
    assert!(inbox.join(AMBIGUOUS.0).is_file());
    assert!(inbox.join(broken.0).is_file());
    assert_eq!(romfiles_on_disk(&mut env).await, 0);
}
