use super::*;

#[tokio::test]
async fn test() {
    // given an update that gives the data tracks each other's names
    let (mut env, system_directory) = gdi_library(&[("Game A", 11)]).await;
    let files = files_on_disk(&system_directory);
    let (dat_path, _) = write_gdi_dat(&env, "20260202", &[("Game A", 11)]);
    let dat = std::fs::read_to_string(&dat_path).unwrap();
    let dat = dat
        .replace("track01.bin", "track03.new")
        .replace("track03.bin", "track01.bin")
        .replace("track03.new", "track03.bin");
    std::fs::write(&dat_path, dat).unwrap();

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then both stay where they are, without a romfile
    assert_eq!(files_on_disk(&system_directory), files);
    let others: BTreeMap<String, String> = files
        .into_iter()
        .filter(|(path, _)| !path.ends_with(".bin"))
        .collect();
    assert_eq!(files_in_database(&mut env).await, others);
    assert_eq!(env.romfiles().await.len(), others.len());
    assert_eq!(
        completions(&mut env).await["Game A"],
        Completion::Partial as i64
    );
    assert_taken_places(
        &output,
        &system_directory,
        &[
            ("Game A/track01.bin", "Game A/track03.bin"),
            ("Game A/track03.bin", "Game A/track01.bin"),
        ],
    );
}
