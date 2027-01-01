use super::*;
use crate::test_support::{
    SyntheticGdiGame, SyntheticGdiSpec, TestEnv, dir_entry_names, write_zip,
};

/// Exports two GDI sets, and checks that "Game A", whose sheet is not good, is exported
/// to `ORIGINAL` all the same, but for `changed`, and skipped to `GDI` and `CHD` with
/// `warning`. "Game B" is exported to all three.
async fn assert_only_to_original(
    env: &mut TestEnv,
    games: &[SyntheticGdiGame],
    changed: &[&str],
    warning: &str,
) -> PathBuf {
    for (format, game_b) in [("GDI", "Game B"), ("CHD", "Game B.chd")] {
        let destination = new_destination(env, format);
        let output = export_gdi_games(env, &[format], &destination).await;
        assert!(output.contains(warning), "{output}");
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([game_b.to_owned()])
        );
    }

    let destination = new_destination(env, "ORIGINAL");
    export_gdi_games(env, &["ORIGINAL"], &destination).await;
    let folder = destination.join("Game A");
    let names = dir_entry_names(&folder);
    assert_eq!(names, games[0].file_hashes.keys().cloned().collect());
    for name in changed {
        std::fs::rename(folder.join(name), destination.join(name)).unwrap();
    }
    assert_gdi_folder_without(&folder, &games[0], changed);
    assert_gdi_folder_without(&destination.join("Game B"), &games[1], &[]);
    destination
}

/// The sheet of "Game A", loose and in a ZIP, is the one its DAT lists.
async fn assert_listed_sheet(spec: fn() -> SyntheticGdiSpec<'static>, warning: &str) {
    for format in ["ORIGINAL", "ZIP"] {
        let (mut env, set) = gdi_sets_with(format, spec()).await;
        assert_only_to_original(&mut env, &set.games, &[], warning).await;
    }
}

#[tokio::test]
async fn test_damaged() {
    for format in ["ORIGINAL", "ZIP"] {
        let (mut env, set) = gdi_sets(format).await;
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        if format == "ZIP" {
            let folder = &set.games[0].folder;
            let mut files = ["disc.gdi", "track01.bin", "track02.raw", "track03.bin"]
                .map(|name| (name, std::fs::read(folder.join(name)).unwrap()));
            files[0].1 = b"damaged".to_vec();
            let entries = files.each_ref().map(|(name, data)| (*name, &**data));
            let path = directory.join("Game A.zip");
            write_zip(&path, &entries, zip::CompressionMethod::Stored);
        } else {
            std::fs::write(directory.join("Game A/disc.gdi"), b"damaged").unwrap();
        }

        let warning = "Failed to export \"Game A\": Failed to check \"";
        let destination =
            assert_only_to_original(&mut env, &set.games, &["disc.gdi"], warning).await;
        let sheet = std::fs::read(destination.join("disc.gdi")).unwrap();
        assert_eq!(sheet, b"damaged");
    }
}

#[tokio::test]
async fn test_two_sheets() {
    let spec = || SyntheticGdiSpec {
        other_files: &[("other.gdi", b"0\n")],
        ..Default::default()
    };
    assert_listed_sheet(spec, "Multiple GDI sheets found, \"").await;
}

#[tokio::test]
async fn test_overlapping_tracks() {
    let spec = || SyntheticGdiSpec {
        sheet: Some(
            b"3\n\
              1 0 4 2352 track01.bin 0\n\
              2 15 0 2352 track02.raw 0\n\
              3 45000 4 2352 track03.bin 0\n",
        ),
        ..Default::default()
    };
    let warning = "has \"track02.raw\" start before the end of \"track01.bin\", skipping";
    assert_listed_sheet(spec, warning).await;
}

#[tokio::test]
async fn test_unquoted_names_with_spaces() {
    let spec = || SyntheticGdiSpec {
        track_names: Some(["track 1.bin", "track 2.raw", "track 3.bin"]),
        ..Default::default()
    };
    let warning = "cannot be read or lists a track its game lacks, skipping";
    assert_listed_sheet(spec, warning).await;
}

#[tokio::test]
async fn test_not_utf8() {
    let spec = || SyntheticGdiSpec {
        sheet: Some(b"3\n1 0 4 2352 \xe9.bin 0\n"),
        ..Default::default()
    };
    assert_listed_sheet(spec, "Failed to read \"").await;
}

/// The sheet does not find its tracks where the case of a name matters.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn test_names_in_another_case() {
    let spec = || SyntheticGdiSpec {
        sheet: Some(
            b"3\n\
              1 0 4 2352 Track01.bin 0\n\
              2 450 0 2352 track02.raw 0\n\
              3 45000 4 2352 track03.bin 0\n",
        ),
        ..Default::default()
    };
    let warning = "lists \"track01.bin\" as \"Track01.bin\", in another case, skipping";
    assert_listed_sheet(spec, warning).await;
}
