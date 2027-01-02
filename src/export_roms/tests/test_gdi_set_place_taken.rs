use super::*;
use crate::test_support::{TestEnv, dir_entry_names, snapshot};

/// Exports to `destination`, and checks that "Game A" is skipped with `warning`, and not
/// "Game B".
async fn assert_skipped(env: &mut TestEnv, format: &str, destination: &Path, warning: &str) {
    let output = export_gdi_games(env, &[format], destination).await;
    assert!(output.contains(warning), "{output}");
    let game_b = destination.join(match format {
        "CHD" => "Game B.chd",
        _ => "Game B/disc.gdi",
    });
    assert!(game_b.is_file());
}

#[tokio::test]
async fn test_file_for_the_folder() {
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let destination = new_destination(&env, "export");
    std::fs::write(destination.join("Game A"), b"file").unwrap();
    for format in ["GDI", "ORIGINAL"] {
        assert_skipped(&mut env, format, &destination, "Game A\" is not a folder").await;
        assert_eq!(std::fs::read(destination.join("Game A")).unwrap(), b"file");
    }
}

#[tokio::test]
async fn test_folder_for_a_file() {
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let destination = new_destination(&env, "export");
    let folder = destination.join("Game A");
    std::fs::create_dir_all(folder.join("track03.bin")).unwrap();
    std::fs::create_dir(destination.join("Game A.chd")).unwrap();
    for (format, warning) in [
        ("GDI", "track03.bin\" is a folder"),
        ("ORIGINAL", "track03.bin\" is a folder"),
        ("CHD", "Game A.chd\" is a folder"),
    ] {
        assert_skipped(&mut env, format, &destination, warning).await;
        assert_eq!(
            dir_entry_names(&folder),
            HashSet::from(["track03.bin".to_owned()])
        );
    }
}

#[tokio::test]
async fn test_library_folders() {
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let files = snapshot(&env.rom_directory);
    for format in ["GDI", "ORIGINAL"] {
        let directory = directory.to_str().unwrap();
        let error = env
            .run(&["export-roms", "-s", "%", "-f", format, "-d", directory])
            .await
            .unwrap_err();
        let refusal = "Refusing to overwrite managed library files in";
        assert!(error.to_string().contains(refusal), "{error}");
        assert_eq!(snapshot(&env.rom_directory), files);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn test_link_to_library_file() {
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let destination = new_destination(&env, "export");
    std::fs::create_dir(destination.join("Game A")).unwrap();
    let name = "Game A/track01.bin";
    std::os::unix::fs::symlink(directory.join(name), destination.join(name)).unwrap();
    let warning = "Refusing to overwrite managed library file";
    for format in ["GDI", "ORIGINAL"] {
        assert_skipped(&mut env, format, &destination, warning).await;
    }
}
