use super::*;
use crate::test_support::{TestEnv, dir_entry_names, write_zip};

/// Exports two GDI sets to each format, and checks that "Game A" is skipped with the
/// warning given for it, and not "Game B".
async fn assert_skipped(env: &mut TestEnv, warnings: [(&str, &str); 3]) {
    for (format, warning) in warnings {
        let destination = new_destination(env, format);
        let output = export_gdi_games(env, &[format], &destination).await;
        assert!(output.contains(warning), "{output}");
        let game_b = match format {
            "CHD" => "Game B.chd",
            _ => "Game B",
        };
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([game_b.to_owned()])
        );
    }
}

#[tokio::test]
async fn test_loose_missing_track() {
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("Game A/track03.bin")).unwrap();
    let beside = "does not have \"track03.bin\" beside it, skipping";
    let copy = "Failed to export \"Game A\": Failed to copy \"";
    let warnings = [("CHD", beside), ("GDI", beside), ("ORIGINAL", copy)];
    assert_skipped(&mut env, warnings).await;
}

/// Only `ORIGINAL` needs a file that the sheet does not list.
#[tokio::test]
async fn test_loose_missing_other_file() {
    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("Game B/IP.BIN")).unwrap();
    for (format, names) in [
        ("CHD", vec!["Game A.chd", "Game B.chd"]),
        ("GDI", vec!["Game A", "Game B"]),
        ("ORIGINAL", vec!["Game A"]),
    ] {
        let destination = new_destination(&env, format);
        let output = export_gdi_games(&mut env, &[format], &destination).await;
        assert_eq!(
            output.contains("Failed to export \"Game B\": Failed to copy \""),
            format == "ORIGINAL",
            "{output}"
        );
        let names = names.into_iter().map(str::to_owned).collect();
        assert_eq!(dir_entry_names(&destination), names);
    }
}

#[tokio::test]
async fn test_archive_missing_track() {
    let (mut env, set) = gdi_sets("ZIP").await;
    let system = env.system().await;
    let path = env.system_directory(&system).await.join("Game A.zip");
    let folder = &set.games[0].folder;
    let files = ["disc.gdi", "track01.bin", "track02.raw"]
        .map(|name| (name, std::fs::read(folder.join(name)).unwrap()));
    let entries = files.each_ref().map(|(name, data)| (*name, &**data));
    write_zip(&path, &entries, zip::CompressionMethod::Stored);
    let warning = "Failed to find \"track03.bin\" in \"";
    let warnings = ["CHD", "GDI", "ORIGINAL"].map(|format| (format, warning));
    assert_skipped(&mut env, warnings).await;
}

/// The export fails once it has begun to write.
#[cfg(unix)]
#[tokio::test]
async fn test_unreadable_track() {
    use std::os::unix::fs::PermissionsExt;

    let (mut env, _) = gdi_sets("ORIGINAL").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let path = directory.join("Game A/track03.bin");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    // root reads it all the same
    if std::fs::File::open(&path).is_err() {
        let warning = "Failed to export \"Game A\"";
        let warnings = ["CHD", "GDI", "ORIGINAL"].map(|format| (format, warning));
        assert_skipped(&mut env, warnings).await;
    }
}
