use super::*;
use crate::test_support::{TestEnv, create_cd_chd, dir_entry_names, snapshot, write_zip};

const ALL: &[&str] = &["7Z", "CHD", "GDI", "ORIGINAL", "ZIP"];
/// Those for which the tracks come out of the CHD.
const EXTRACTED: &[&str] = &["7Z", "GDI", "ORIGINAL", "ZIP"];

/// The name a set is exported to.
fn exported_name(game: &str, format: &str) -> String {
    match format {
        "GDI" | "ORIGINAL" => game.to_owned(),
        _ => format!("{game}.{}", format.to_lowercase()),
    }
}

/// A library of two GDI sets in CHDs, both exported to `env.tmp_directory`, in a folder
/// for each format, and the directory of its system.
async fn exported_sets() -> (TestEnv, PathBuf) {
    let (mut env, _) = gdi_sets("CHD").await;
    for format in ALL {
        let destination = new_destination(&env, format);
        export_gdi_games(&mut env, &[format], &destination).await;
    }
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    (env, directory)
}

/// Exports again to `formats`, and checks that `game` alone is skipped, with `warning`,
/// what was exported of it before left as it was.
async fn assert_skipped(env: &mut TestEnv, game: &str, formats: &[&str], warning: &str) {
    for format in formats {
        let destination = env.tmp_directory.join(format);
        let other = match game {
            "Game A" => "Game B",
            _ => "Game A",
        };
        let other = destination.join(exported_name(other, format));
        match other.is_dir() {
            true => std::fs::remove_dir_all(&other).unwrap(),
            false => std::fs::remove_file(&other).unwrap(),
        }
        let before = snapshot(&destination);

        let output = export_gdi_games(env, &[format], &destination).await;

        assert!(
            output.contains(&format!("Failed to export \"{game}\": ")) && output.contains(warning),
            "{format}: {output}"
        );
        assert!(other.exists(), "{format}");
        let mut after = snapshot(&destination);
        after.retain(|(path, ..)| !path.starts_with(&other));
        assert_eq!(after, before, "{format}");
    }
}

#[tokio::test]
async fn test_missing_chd() {
    let (mut env, directory) = exported_sets().await;
    std::fs::remove_file(directory.join("Game A.chd")).unwrap();
    assert_skipped(
        &mut env,
        "Game A",
        ALL,
        "Failed to read \"Sega - Dreamcast/Game A.chd\": ",
    )
    .await;
}

/// Writes zeros over 20,000 bytes of the file at `path` from `offset` on.
fn damage(path: &Path, offset: usize) {
    let mut data = std::fs::read(path).unwrap();
    data[offset..][..20_000].fill(0);
    std::fs::write(path, data).unwrap();
}

#[tokio::test]
async fn test_damaged_chd_header() {
    let (mut env, directory) = exported_sets().await;
    damage(&directory.join("Game A.chd"), 0);
    let warning = "Failed to read \"Sega - Dreamcast/Game A.chd\": Not a valid chd, skipping";
    assert_skipped(&mut env, "Game A", ALL, warning).await;
}

/// Its tracks can't be extracted. To `CHD` they need not be, and the CHD is copied as
/// another game's is.
#[tokio::test]
async fn test_damaged_chd_data() {
    let (mut env, directory) = exported_sets().await;
    let path = directory.join("Game A.chd");
    damage(&path, 600);
    let warning = "Failed to extract \"";
    assert_skipped(&mut env, "Game A", EXTRACTED, warning).await;

    let destination = env.tmp_directory.join("CHD");
    export_gdi_games(&mut env, &["CHD"], &destination).await;
    let exported = std::fs::read(destination.join("Game A.chd")).unwrap();
    assert!(exported == std::fs::read(&path).unwrap());
}

/// The CHD is good, but its tracks are another set's.
#[tokio::test]
async fn test_other_tracks() {
    let (mut env, directory) = exported_sets().await;
    let folder = env.tmp_directory.join("staging/Game A");
    std::fs::write(folder.join("track02.raw"), [1; 16 * 2352]).unwrap();
    let path = directory.join("Game A.chd");
    std::fs::remove_file(&path).unwrap();
    create_cd_chd(&folder.join("disc.gdi"), &path).await;
    let warning = "CHD track mismatch: \"track02.raw\", skipping";
    assert_skipped(&mut env, "Game A", EXTRACTED, warning).await;
}

/// The CHD has a track less than the game has ROMs for.
#[tokio::test]
async fn test_missing_track() {
    let (mut env, directory) = exported_sets().await;
    let folder = env.tmp_directory.join("staging/Game A");
    let sheet = "2\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n";
    std::fs::write(folder.join("two.gdi"), sheet).unwrap();
    let path = directory.join("Game A.chd");
    std::fs::remove_file(&path).unwrap();
    create_cd_chd(&folder.join("two.gdi"), &path).await;
    let warning = "CHD track count mismatch: expected 3, got 2, skipping";
    assert_skipped(&mut env, "Game A", ALL, warning).await;
}

#[tokio::test]
async fn test_missing_sheet() {
    let (mut env, directory) = exported_sets().await;
    std::fs::remove_file(directory.join("Game A/disc.gdi")).unwrap();
    assert_skipped(&mut env, "Game A", ALL, "Game A/disc.gdi\"").await;
}

/// Only the formats that hold every file need one that is neither sheet nor track.
#[tokio::test]
async fn test_missing_other_file() {
    let (mut env, directory) = exported_sets().await;
    std::fs::remove_file(directory.join("Game B/IP.BIN")).unwrap();
    let formats = ["7Z", "ORIGINAL", "ZIP"];
    assert_skipped(&mut env, "Game B", &formats, "Failed to copy \"").await;
    for format in ["CHD", "GDI"] {
        let destination = new_destination(&env, &format!("{format} again"));
        export_gdi_games(&mut env, &[format], &destination).await;
        assert_eq!(
            dir_entry_names(&destination),
            ["Game A", "Game B"]
                .map(|game| exported_name(game, format))
                .into()
        );
    }
}

/// The archive would be exported in the place of the file it holds.
#[tokio::test]
async fn test_other_file_in_archive() {
    let (mut env, directory) = exported_sets().await;
    let path = directory.join("Game B/IP.BIN");
    std::fs::remove_file(&path).unwrap();
    let zip_path = path.with_extension("zip");
    write_zip(
        &zip_path,
        &[("IP.BIN", b"IP")],
        zip::CompressionMethod::Stored,
    );
    sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
        .bind(env.stored_path(&zip_path))
        .bind(env.stored_path(&path))
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let warning = "One of its files is not in its original format, skipping";
    assert_skipped(&mut env, "Game B", &["7Z", "ORIGINAL", "ZIP"], warning).await;
}

#[tokio::test]
async fn test_two_chds() {
    let roms = [
        ("Game A.gdi", false),
        ("Game A (1).iso", true),
        ("Game A (2).iso", true),
    ];
    for format in ALL {
        assert_game_a_not_exported(&roms, format, "Multiple CHDs found, \"").await;
    }
}
