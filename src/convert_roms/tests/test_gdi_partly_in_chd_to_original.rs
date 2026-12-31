use super::*;
use std::collections::HashSet;

/// The track is loose again, and `sort-roms` puts it with the rest of its set.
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
    let mut expected =
        HashSet::from(names.map(|name| system_directory.join("Dreamcast Game (USA)").join(name)));
    expected.insert(system_directory.join("z disc.iso"));
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(
        HashSet::from_iter(contents(&system_directory).into_keys()),
        expected
    );
    let paths: HashSet<PathBuf> = env
        .romfiles()
        .await
        .iter()
        .map(|romfile| env.romfile_path(romfile))
        .collect();
    assert_eq!(paths, expected);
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
