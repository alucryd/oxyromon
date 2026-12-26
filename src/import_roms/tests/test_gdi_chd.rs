use super::*;
use crate::test_support::RecordingTerm;

const TRACKS: [&str; 3] = ["track01.iso", "track02.raw", "track03.iso"];

/// Imports the CHD of a GDI set that also lists `IP.BIN`, and its loose files, before the CHD
/// when `loose_first`: checks the game's files and its completion after each.
async fn assert_game_completed(loose_first: bool) {
    // given
    let set = gdi_only_set(31);
    let mut roms = as_roms(&set);
    roms.push(("IP.BIN", b"boot".as_slice()));
    let mut env = library_with_files(&[("Game A", &roms)], &[]).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;
    let loose = env.tmp_directory.join("loose");
    std::fs::create_dir(&loose).unwrap();
    std::fs::write(loose.join("disc.gdi"), &set[0].1).unwrap();
    std::fs::write(loose.join("IP.BIN"), b"boot").unwrap();
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game A.chd");

    // when
    let paths = if loose_first {
        [&loose, &dump]
    } else {
        [&dump, &loose]
    };
    import_with_output(&mut env, &["-u", "skip"], paths[0]).await;

    // then the game lacks the others
    let completions: Vec<i64> = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .iter()
        .map(|game| game.completion)
        .collect();
    assert_eq!(completions, [Completion::Partial as i64]);

    // when
    import_with_output(&mut env, &["-u", "skip"], paths[1]).await;

    // then it is complete, its tracks in the CHD
    let games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games.len(), 1);
    assert!(!dump.exists());
    assert_eq!(romfiles_on_disk(&mut env).await, 3);
    assert_eq!(rom_names_at(&mut env, &chd_path).await, TRACKS);

    // and check-roms keeps it
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["check-roms", "-a"]).await.unwrap();
    let output = term.contents();
    assert!(output.contains("\"Game A.chd\" OK"), "{output}");
    assert_eq!(rom_names_at(&mut env, &chd_path).await, TRACKS);
}

#[tokio::test]
async fn test_then_sheet_and_companion() {
    assert_game_completed(false).await;
}

#[tokio::test]
async fn test_after_sheet_and_companion() {
    assert_game_completed(true).await;
}

#[tokio::test]
async fn test_moved_after_renamed_game() {
    // given
    let set = gdi_only_set(31);
    let roms = as_roms(&set);
    let mut env = library_with_files(&[("Game A", &roms)], &[]).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;
    import_with_output(&mut env, &["-u", "skip"], &dump).await;

    // when a DAT update renames the game
    let dat = crate::test_support::logiqx_dat("Test System", &[("Game B", &roms)])
        .replace("<version>", "<version>9");
    let dat_path = env.tmp_directory.join("update.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", "-f", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the CHD follows it
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game B.chd");
    assert_eq!(romfiles_on_disk(&mut env).await, 1);
    assert_eq!(rom_names_at(&mut env, &chd_path).await, TRACKS);
}
