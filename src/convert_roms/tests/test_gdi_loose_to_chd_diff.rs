use super::*;

/// The sheet and the companion count on both sides, as they stay.
#[tokio::test]
async fn test() {
    // given
    let files = gdi_files("", BIN_EXTENSION, 1);
    let size = |name: &str| files.iter().find(|file| file.0 == name).unwrap().1.len() as u64;
    let loose = size("disc.gdi") + size("IP.BIN");
    let set: u64 = files.iter().map(|(_, data)| data.len() as u64).sum();
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game", files)]).await;

    // when
    let output = convert_all(&mut env, &["CHD", "--diff"]).await;

    // then
    let chd = system_directory.join("Game.chd").metadata().unwrap().len();
    let after = loose + chd;
    let expected = format!(
        "Before: {} (100.0%); After: {} ({:.1}%); Original: {}",
        HumanBytes(set),
        HumanBytes(after),
        after as f64 / set as f64 * 100f64,
        HumanBytes(set)
    );
    assert!(output.contains(&expected), "{expected}: {output}");
}

/// Only `--diff` reads the companion.
#[tokio::test]
async fn test_missing_companion() {
    // given
    let sets = ["Game A", "Game B"].map(|game| (game, gdi_files(game, BIN_EXTENSION, 1)));
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let companion = system_directory.join("Game A/Game A IP.BIN");
    std::fs::remove_file(&companion).unwrap();
    let before = game_state(&mut env, "Game A").await;

    // when
    let output = convert_all(&mut env, &["CHD", "--diff"]).await;

    // then
    let warning = format!("Failed to read \"{}\"", companion.display());
    assert!(output.contains(&warning), "{output}");
    assert_eq!(game_state(&mut env, "Game A").await, before);
    assert!(system_directory.join("Game B.chd").is_file());
}
