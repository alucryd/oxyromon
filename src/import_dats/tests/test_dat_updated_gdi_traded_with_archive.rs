use super::*;

/// Updates a library of three GDI sets, the second a ZIP, with a DAT that gives each the name of
/// another and the second a new track 3, listing them in the order `names` gives: the ZIP is
/// extracted where the first set's files were, once they have left.
async fn assert_all_traded(names: [&str; 3]) {
    // given
    let sets = [gdi_set(1), gdi_set(2), gdi_set(3)];
    let (mut env, system_directory) =
        library(&[("A", &sets[0]), ("B", &sets[1]), ("C", &sets[2])], &["B"]).await;
    let archive = files_on_disk(&system_directory)["B.zip"].clone();
    let mut redumped = sets[1].clone();
    redumped[3].1 = synthetic_bytes(700, 4, 3);
    let games = names.map(|name| {
        let files = match name {
            "A" => &redumped,
            "B" => &sets[2],
            _ => &sets[0],
        };
        (name, files)
    });
    let dat_path = write_dat(&env, "20260202", &games);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then
    let mut files = files_in("A", &sets[1]);
    files.remove("A/track03.bin");
    files.extend(files_in("B", &sets[2]));
    files.extend(files_in("C", &sets[0]));
    assert_eq!(files_in_database(&mut env).await, files);
    files.insert("B.zip".to_owned(), archive);
    assert_eq!(files_on_disk(&system_directory), files);
    let completions = completions(&mut env).await;
    assert_eq!(completions["A"], Completion::Partial as i64);
    assert_eq!(completions["B"], Completion::Full as i64);
    assert_eq!(completions["C"], Completion::Full as i64);
    assert_taken_places(&output, &system_directory, &[]);
    assert!(output.contains("Extracted 3 of 4 file(s)"), "{output}");
}

#[tokio::test]
async fn test_after_the_set_in_its_place() {
    assert_all_traded(["A", "B", "C"]).await;
}

#[tokio::test]
async fn test_before_the_set_in_its_place() {
    assert_all_traded(["B", "A", "C"]).await;
}
