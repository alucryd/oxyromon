use super::*;
use crate::test_support::{TestEnv, synthetic_bytes};

/// Imports with `flags` a GDI set's ZIP, which is extracted, while a file the database does not
/// know has a track's place: checks that it stays, and the ZIP too.
async fn assert_file_kept(flags: &[&str]) {
    // given
    let mut env = TestEnv::new().await;
    let other_file = synthetic_bytes(500, 5, 1);

    // when
    let (path, folder, zip_path, output) =
        import_gdi_zip_onto(&mut env, flags, |_| other_file.clone()).await;

    // then
    assert!(std::fs::read(&path).unwrap() == other_file);
    assert!(zip_path.is_file());
    let game_directory = path.parent().unwrap();
    assert_eq!(file_names(game_directory), file_names(&folder));
    for name in ["IP.BIN", "disc.gdi", "track02.raw", "track03.bin"] {
        assert!(
            std::fs::read(game_directory.join(name)).unwrap()
                == std::fs::read(folder.join(name)).unwrap(),
            "{name}"
        );
    }
    let romfiles = romfiles_on_disk(&mut env).await;
    assert_eq!(romfiles.len(), 4);
    assert!(
        !romfiles
            .iter()
            .any(|(path, _)| path.ends_with("track01.bin"))
    );
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 1);
    let warning = format!(
        "Target file \"{}\" already exists, skipping",
        path.display()
    );
    assert_eq!(output.matches(&warning).count(), 1, "{output}");
    assert!(output.contains("Extracted 4 of 6 file(s)"), "{output}");
}

#[tokio::test]
async fn test_without_flags() {
    assert_file_kept(&[]).await;
}

#[tokio::test]
async fn test_trash() {
    assert_file_kept(&["-t"]).await;
}

#[tokio::test]
async fn test_delete() {
    assert_file_kept(&["-d"]).await;
}

#[tokio::test]
async fn test_force() {
    assert_file_kept(&["-f"]).await;
}
