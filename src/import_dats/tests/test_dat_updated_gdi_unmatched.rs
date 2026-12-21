use super::*;

#[tokio::test]
async fn test() {
    // given an update that drops a game and gives its name to another
    let (mut env, system_directory) = gdi_library(&[("Game 1", 11), ("Game 2", 22)]).await;
    let files = files_on_disk(&system_directory);
    let (dat_path, games) = write_gdi_dat(&env, "20260202", &[("Game 2", 11)]);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then the dropped game's files are trashed, with the sheet the other one has already, and
    // the other game's take their place
    let set = gdi_files("Game 2", &games[0]);
    let trash: BTreeMap<String, String> = files
        .into_iter()
        .filter(|(path, _)| path.starts_with("Game 2/") || path.ends_with("disc.gdi"))
        .filter(|(path, _)| path != "Game 2/disc.gdi")
        .map(|(path, sha1)| {
            (
                path.replace("Game 1/", "Trash/")
                    .replace("Game 2/", "Trash/"),
                sha1,
            )
        })
        .collect();
    let mut expected = set.clone();
    expected.extend(trash);
    assert_eq!(files_on_disk(&system_directory), expected);
    assert_eq!(files_in_database(&mut env).await, set);
    assert_eq!(env.romfiles().await.len(), expected.len());
    assert_eq!(
        completions(&mut env).await["Game 2"],
        Completion::Full as i64
    );
    assert!(!system_directory.join("Game 1").exists());
    assert_taken_places(&output, &system_directory, &[]);
}
