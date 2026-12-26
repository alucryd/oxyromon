use super::*;

const GAMES: [&str; 2] = ["Game A (USA)", "Game B (USA)"];

/// Converts loose GDI sets, whose files have the same names, to CHD and back with
/// `flags`, sorting in between, and checks the files and rows after each step.
async fn assert_round_trip(subfolders: &str, extension: &str, games: usize, flags: &[&str]) {
    // given
    let sets: Vec<(&str, GdiFiles)> = GAMES[..games]
        .iter()
        .zip(1..)
        .map(|(game, seed)| (*game, gdi_files("", extension, seed)))
        .collect();
    let (mut env, system_directory) = loose_gdi_sets(subfolders, &sets).await;
    let before = contents(&system_directory);
    assert_eq!(before.len(), 5 * games);
    let system = env.system().await;

    // when
    convert_all(&mut env, &[&["CHD"], flags].concat()).await;

    // then
    let folder = |game: &str| match subfolders {
        "never" => system_directory.clone(),
        _ => system_directory.join(game),
    };
    let mut kept = Vec::new();
    for (game, _) in &sets {
        for name in ["disc.gdi", "IP.BIN"] {
            let path = folder(game).join(name);
            assert_eq!(std::fs::read(&path).unwrap(), before[&path]);
            kept.push(path);
        }
        kept.push(folder(game).join(format!("{game}.chd")));
    }
    kept.sort();
    let paths: Vec<PathBuf> = contents(&system_directory).into_keys().collect();
    assert_eq!(paths, kept);
    assert_eq!(env.romfiles().await.len(), kept.len());
    assert_all_complete(&mut env).await;

    // when
    let files = snapshot(&system_directory);
    let output = convert_all(&mut env, &[&["CHD"], flags].concat()).await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    assert_eq!(snapshot(&system_directory), files);

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    convert_all(&mut env, &[&["ORIGINAL"], flags].concat()).await;

    // then
    assert_eq!(contents(&system_directory), before);
    assert_eq!(env.romfiles().await.len(), before.len());
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), before.len());
    assert_all_complete(&mut env).await;
    let files = snapshot(&system_directory);
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_directory), files);
}

#[tokio::test]
async fn test_bin_tracks_in_the_systems_directory() {
    assert_round_trip("never", BIN_EXTENSION, 1, &[]).await;
}

#[tokio::test]
async fn test_iso_tracks_in_the_systems_directory() {
    assert_round_trip("never", ISO_EXTENSION, 1, &[]).await;
}

/// `sort-roms` moves the CHDs out of their games' folders.
#[tokio::test]
async fn test_in_folders_without_the_chds() {
    assert_round_trip("multiple", BIN_EXTENSION, 2, &[]).await;
}

#[tokio::test]
async fn test_in_folders() {
    assert_round_trip("always", ISO_EXTENSION, 2, &[]).await;
}

#[tokio::test]
async fn test_no_check() {
    assert_round_trip("always", BIN_EXTENSION, 2, &["--no-check"]).await;
}
