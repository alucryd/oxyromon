use super::*;

#[tokio::test]
async fn test() {
    // given an update that gives a GDI set's name to a second game and the second's to a third,
    // neither a GDI set, while a file the database does not know has the set's track 1's place
    let (set, second, third) = (gdi_set(1), other_game(2), other_game(3));
    let (mut env, system_directory) = library(
        &[("Game", &set), ("Second", &second), ("Third", &third)],
        &[],
    )
    .await;
    let other_file = synthetic_bytes(600, 4, 1);
    let taken_path = system_directory.join("Game (GDI)").join("track01.bin");
    std::fs::create_dir(taken_path.parent().unwrap()).unwrap();
    std::fs::write(&taken_path, &other_file).unwrap();
    let dat_path = write_dat(
        &env,
        "20260202",
        &[
            ("Game", &second),
            ("Second", &third),
            ("Third", &other_game(5)),
            ("Game (GDI)", &set),
        ],
    );
    let track01s: Vec<(String, String)> = files_on_disk(&system_directory)
        .into_iter()
        .filter(|(path, _)| path.ends_with("track01.bin"))
        .collect();

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then the track stays where it is, and so do the files that wait for its place in turn
    let mut files = files_in("Game (GDI)", &set);
    files.extend(files_in("Game", &second));
    files.extend(files_in("Second", &third));
    files.retain(|path, _| !path.ends_with("track01.bin"));
    assert_eq!(files_in_database(&mut env).await, files);
    files.extend(track01s);
    assert_eq!(files_on_disk(&system_directory), files);
    assert_taken_places(
        &output,
        &system_directory,
        &[
            ("Game/track01.bin", "Game (GDI)/track01.bin"),
            ("Second/track01.bin", "Game/track01.bin"),
            ("Third/track01.bin", "Second/track01.bin"),
        ],
    );
}
