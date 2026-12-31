use super::*;
use std::sync::{Arc, Mutex};

/// A library of one GDI set, in the format `from`, and its directory.
async fn set_to_convert(from: &str) -> (TestEnv, PathBuf) {
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    if from != "ORIGINAL" {
        convert_all(&mut env, &[from]).await;
    }
    (env, system_directory)
}

/// The files under `directory`. A folder in it changes with the files this run stages.
fn files(directory: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut files = snapshot(directory);
    files.retain(|(path, ..)| path.is_file());
    files
}

/// Another run converts the set `from` a format to `format` once this one has made its
/// files and before it moves them: the other run's files and rows stay.
async fn assert_converted_once(from: &str, format: &'static str) {
    // given
    let (mut env, system_directory) = set_to_convert(from).await;
    let mut other = other_connection(&mut env).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let converted = Arc::new(Mutex::new(Vec::new()));
    let (found, directory) = (converted.clone(), system_directory.clone());
    term.on_text("Moving to", move || {
        block_on(async move {
            let matches = subcommand().get_matches_from(["convert-roms", "-a", "-f", format]);
            main(&mut other, &matches, &ProgressBar::hidden())
                .await
                .unwrap();
        });
        *found.lock().unwrap() = files(&directory);
    });

    // when
    env.run(&["convert-roms", "-a", "-f", format])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("converted or moved meanwhile, skipping"),
        "{output}"
    );
    assert_eq!(files(&system_directory), *converted.lock().unwrap());
    assert_all_complete(&mut env).await;
}

/// Something puts a file at `name`, a place this run needs to convert the set `from`
/// a format to `format`, before this run moves its files. It is not replaced, nor
/// deleted, whether this run goes on or, `is_locked`, never gets the write lock.
async fn assert_place_kept(from: &str, format: &str, name: &str, is_locked: bool) {
    // given
    let (mut env, system_directory) = set_to_convert(from).await;
    let path = system_directory.join(name);
    let rows = env.rows().await;
    let mut expected = contents(&system_directory);
    expected.insert(path.clone(), b"other".to_vec());
    let mut other = other_connection(&mut env).await;
    if is_locked {
        sqlx::query("PRAGMA busy_timeout = 0")
            .execute(&mut *env.connection)
            .await
            .unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut other)
            .await
            .unwrap();
    }
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    term.on_text("Moving to", move || {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"other").unwrap();
    });

    // when
    let result = env.run(&["convert-roms", "-a", "-f", format]).await;

    // then
    if is_locked {
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains("locked"), "{error}");
    } else {
        result.unwrap();
        let output = term.contents();
        assert!(
            output.contains(&format!("{name}\" already exists, skipping")),
            "{output}"
        );
    }
    assert_eq!(contents(&system_directory), expected);
    assert_eq!(env.rows().await, rows);
}

#[tokio::test]
async fn test_other_run_committed_to_chd() {
    assert_converted_once("ORIGINAL", "CHD").await;
}

#[tokio::test]
async fn test_other_run_committed_to_original() {
    assert_converted_once("CHD", "ORIGINAL").await;
}

#[tokio::test]
async fn test_other_run_not_committed_to_chd() {
    assert_place_kept("ORIGINAL", "CHD", "Game.chd", true).await;
}

#[tokio::test]
async fn test_other_run_not_committed_to_original() {
    assert_place_kept("CHD", "ORIGINAL", "Game/track03.bin", true).await;
}

#[tokio::test]
async fn test_place_taken_to_chd() {
    assert_place_kept("ORIGINAL", "CHD", "Game.chd", false).await;
}

#[tokio::test]
async fn test_place_taken_to_original() {
    assert_place_kept("CHD", "ORIGINAL", "Game/track03.bin", false).await;
}

#[tokio::test]
async fn test_other_run_committed_from_archive() {
    for format in ["ZIP", "7Z"] {
        assert_converted_once(format, "CHD").await;
    }
}

#[tokio::test]
async fn test_other_run_not_committed_from_archive() {
    assert_place_kept("ZIP", "CHD", "Game/IP.BIN", true).await;
}

/// The files placed before the one whose place is taken go too.
#[tokio::test]
async fn test_place_taken_from_archive() {
    for name in ["Game.chd", "Game/disc.gdi", "Game/IP.BIN"] {
        assert_place_kept("ZIP", "CHD", name, false).await;
    }
}

#[tokio::test]
async fn test_other_run_committed_to_archive() {
    for format in ["ZIP", "7Z"] {
        assert_converted_once("CHD", format).await;
    }
}

#[tokio::test]
async fn test_other_run_not_committed_to_archive() {
    assert_place_kept("CHD", "ZIP", "Game.zip", true).await;
}

#[tokio::test]
async fn test_place_taken_to_archive() {
    assert_place_kept("CHD", "ZIP", "Game.zip", false).await;
    assert_place_kept("CHD", "7Z", "Game.7z", false).await;
}
