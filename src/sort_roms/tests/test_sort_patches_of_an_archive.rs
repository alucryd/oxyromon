use super::*;
use crate::test_support::write_zip;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";

/// Imports the ROMs of `games` from a folder per game.
async fn import(env: &mut TestEnv, games: &[GameRoms<'_>]) {
    for (index, (_, files)) in games.iter().enumerate() {
        let folder = env.tmp_directory.join(index.to_string());
        std::fs::create_dir(&folder).unwrap();
        for (name, data) in *files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        let folder = folder.to_str().unwrap();
        env.run(&["import-roms", "-u", "first", folder])
            .await
            .unwrap();
    }
}

/// Imports an IPS patch that sets the first byte of the ROM to `byte`.
async fn import_patch(env: &mut TestEnv, game: &str, rom_name: &str, byte: u8) {
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let game = games.iter().find(|other| other.name == game).unwrap();
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    let rom = roms.iter().find(|rom| rom.name == rom_name).unwrap();
    let path = env.tmp_directory.join("patch.ips");
    std::fs::write(&path, [b"PATCH\0\0\0\0\x01", &[byte][..], b"EOF"].concat()).unwrap();
    let path = path.to_str().unwrap();
    env.run(&["import-patches", path, "--rom", &rom.id.to_string()])
        .await
        .unwrap();
}

/// The system's files, by their path in its folder, with their contents.
async fn files(env: &mut TestEnv) -> BTreeMap<String, Vec<u8>> {
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    snapshot(&directory)
        .into_iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| {
            let name = path.strip_prefix(&directory).unwrap().to_str().unwrap();
            (name.to_owned(), std::fs::read(&path).unwrap())
        })
        .collect()
}

/// Both would take the archive's name, so one would replace the other: they stay with
/// the archive, and the other games are sorted.
#[tokio::test]
async fn test_two_for_one_place() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        (ALPHA, &[("a.rom", b"alpha one"), ("b.rom", b"alpha two")]),
        (BETA, &[("c.rom", b"beta")]),
    ];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    import(&mut env, &games).await;
    import_patch(&mut env, ALPHA, "a.rom", b'1').await;
    import_patch(&mut env, ALPHA, "b.rom", b'2').await;
    env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();
    let mut expected = files(&mut env).await;
    for name in ["Alpha (USA).zip", "a.ips", "b.ips"] {
        assert!(expected.contains_key(name), "{name}: {:?}", expected.keys());
    }
    let beta = expected.remove("Beta (Europe).zip").unwrap();
    expected.insert("1G1R/Beta (Europe).zip".to_owned(), beta);

    for _ in 0..2 {
        // when
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        env.run(&["sort-roms", "-a", "-y", "-o", "US", "EU"])
            .await
            .unwrap();

        // then
        assert_eq!(files(&mut env).await, expected);
        for romfile in env.romfiles().await {
            assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
        }
        let output = term.contents();
        assert!(
            output
                .contains("leaving \"Test System/Alpha (USA).zip\" and its patches where they are"),
            "{output}"
        );
    }
}

/// The archive goes to the place of the first of its games, and the run stops at the
/// second: its patch has left the trash by then, as `purge-roms --trash` would delete it.
#[tokio::test]
async fn test_archive_that_another_game_took() {
    // given an archive in the trash that holds two games, the second with a patch
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [(ALPHA, &[("a.rom", b"a")]), (BETA, &[("b.rom", b"b")])];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    let system = env.system().await;
    let trash = env.system_directory(&system).await.join("Trash");
    std::fs::create_dir_all(&trash).unwrap();
    let [archive, patch] = ["both.zip", "both.ips"].map(|name| trash.join(name));
    let entries: [(&str, &[u8]); 2] = [("a.rom", b"a"), ("b.rom", b"b")];
    write_zip(&archive, &entries, zip::CompressionMethod::Stored);
    std::fs::write(&patch, b"patch").unwrap();
    let mut roms = vec![];
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        roms.extend(find_roms_by_game_id_no_parents(&mut env.connection, game.id).await);
    }
    create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &archive,
        &roms.iter().collect::<Vec<_>>(),
        Some(system.id),
    )
    .await
    .unwrap();
    let patch_id = CommonRomfile::from_path(&patch)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Patch,
            Some(system.id),
        )
        .await
        .unwrap();
    let rom = roms.iter().find(|rom| rom.name == "b.rom").unwrap();
    create_patch(&mut env.connection, "patch", 0, rom.id, patch_id).await;

    // when both are wanted
    let error = env
        .run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "EU"])
        .await
        .unwrap_err();

    // then
    let error = error.to_string();
    assert!(error.contains("has already moved it"), "{error}");
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    assert_eq!(
        files(&mut env).await.into_keys().collect::<Vec<_>>(),
        ["1G1R/Alpha (USA).zip", "Beta (Europe).ips"]
    );
}
