use super::*;
use crate::test_support::dir_entry_names;
use std::collections::HashSet;

/// The track is loose again beside the rest of its set.
#[tokio::test]
async fn test_one_chd() {
    // given
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    let system = env.system().await;

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then
    let names = ["disc.gdi", "track01.iso", "track02.raw", "track03.iso"];
    let system_directory = env.system_directory(&system).await;
    let mut expected = HashSet::from(names.map(str::to_owned));
    expected.insert("z disc.iso".to_owned());
    assert_eq!(dir_entry_names(&system_directory), expected);
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(dir_entry_names(&system_directory), expected);
    let paths: HashSet<PathBuf> = env
        .romfiles()
        .await
        .iter()
        .map(|romfile| env.romfile_path(romfile))
        .collect();
    let expected = expected.iter().map(|name| system_directory.join(name));
    assert_eq!(paths, expected.collect());
}

#[tokio::test]
async fn test_two_chds_skips_game() {
    assert_game_a_skipped(
        &[
            ("Game A.gdi", false),
            ("Game A (1).iso", true),
            ("Game A (2).iso", true),
        ],
        "ORIGINAL",
        "Multiple CHDs found, \"Sega - Dreamcast/Game A (1).chd\" and \"Sega - Dreamcast/Game A (2).chd\", skipping",
    )
    .await;
}

/// The set's tracks are in its CHD, which no CUE sheet comes with.
#[tokio::test]
async fn test_cd_chd_skips_game() {
    assert_game_a_skipped(
        &[
            ("Game A.gdi", false),
            ("Game A (1).bin", true),
            ("Game A (2).bin", true),
        ],
        "ORIGINAL",
        "No CUE file for \"Sega - Dreamcast/Game A.chd\", skipping",
    )
    .await;
}
