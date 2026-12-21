use super::*;

#[tokio::test]
async fn test() {
    // given
    let (mut env, system_directory) = gdi_library(&[("Game A", 11), ("Game B", 22)]).await;
    let files = files_on_disk(&system_directory);
    let (dat_path, _) = write_gdi_dat(&env, "20260202", &[("Game A", 22), ("Game B", 11)]);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then each file stays where it is, and only the sheets, which are alike, have a romfile
    assert_eq!(files_on_disk(&system_directory), files);
    let sheets: BTreeMap<String, String> = files
        .into_iter()
        .filter(|(path, _)| path.ends_with("disc.gdi"))
        .collect();
    assert_eq!(files_in_database(&mut env).await, sheets);
    assert_eq!(env.romfiles().await.len(), 2);
    for game_name in ["Game A", "Game B"] {
        assert_eq!(
            completions(&mut env).await[game_name],
            Completion::Partial as i64
        );
    }
    assert_taken_places(
        &output,
        &system_directory,
        &[
            ("Game A/IP.BIN", "Game B/IP.BIN"),
            ("Game A/track01.bin", "Game B/track01.bin"),
            ("Game A/track02.raw", "Game B/track02.raw"),
            ("Game A/track03.bin", "Game B/track03.bin"),
            ("Game B/IP.BIN", "Game A/IP.BIN"),
            ("Game B/track01.bin", "Game A/track01.bin"),
            ("Game B/track02.raw", "Game A/track02.raw"),
            ("Game B/track03.bin", "Game A/track03.bin"),
        ],
    );
}
