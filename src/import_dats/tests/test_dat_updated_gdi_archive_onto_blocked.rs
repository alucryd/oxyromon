use super::*;

#[tokio::test]
async fn test() {
    // given an update that renames a GDI set and gives its name to another, a ZIP it has a new
    // track 3 for, while a file the database does not know has the first set's track 1's place
    let (set, zipped) = (gdi_set(1), gdi_set(2));
    let (mut env, system_directory) = library(&[("A", &set), ("B", &zipped)], &["B"]).await;
    let mut files = files_on_disk(&system_directory);
    files.retain(|path, _| path == "B.zip");
    let other_file = synthetic_bytes(600, 4, 1);
    let taken_path = system_directory.join("A (USA)").join("track01.bin");
    std::fs::create_dir(taken_path.parent().unwrap()).unwrap();
    std::fs::write(&taken_path, &other_file).unwrap();
    let mut redumped = zipped.clone();
    redumped[3].1 = synthetic_bytes(700, 4, 3);
    let dat_path = write_dat(&env, "20260202", &[("A", &redumped), ("A (USA)", &set)]);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then the first set's track 1 stays where it is, and the ZIP keeps the one that goes there
    let mut imported = files_in("A (USA)", &set);
    imported.extend(files_in("A", &zipped));
    imported.remove("A/track01.bin");
    imported.remove("A/track03.bin");
    let track01 = imported.remove("A (USA)/track01.bin").unwrap();
    assert_eq!(files_in_database(&mut env).await, imported);
    files.extend(imported);
    files.insert("A/track01.bin".to_owned(), track01);
    files.insert("A (USA)/track01.bin".to_owned(), rom_hashes(&other_file).3);
    assert_eq!(files_on_disk(&system_directory), files);
    for game_name in ["A", "A (USA)"] {
        assert_eq!(
            completions(&mut env).await[game_name],
            Completion::Partial as i64
        );
    }
    let blocked_path = system_directory.join("A").join("track01.bin");
    for warning in [
        format!(
            "Target file \"{}\" already exists, leaving \"{}\" where it is",
            taken_path.display(),
            blocked_path.display()
        ),
        format!(
            "Target file \"{}\" already exists, skipping",
            blocked_path.display()
        ),
    ] {
        assert_eq!(output.matches(&warning).count(), 1, "{warning}\n{output}");
    }
    assert!(output.contains("Extracted 2 of 4 file(s)"), "{output}");
}
