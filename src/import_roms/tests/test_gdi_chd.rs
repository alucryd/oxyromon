use super::*;
use crate::test_support::{RecordingTerm, TestEnv, logiqx_dat, synthetic_bytes};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let game_name = "Iso Gdi Game (USA)";
    // as in `gdi_only_set`, only a GDI extraction gives these tracks back
    let track1 = synthetic_bytes(450 * 2048, 31, 1);
    let track2 = synthetic_bytes(16 * 2352, 31, 2);
    let track3 = synthetic_bytes(16 * 2048, 31, 3);
    let gdi_content =
        b"3\n1 0 4 2048 track01.iso 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.iso 0\n";

    let staging = env.tmp_directory.join("staging");
    let gdi_dir = staging.join(game_name);
    std::fs::create_dir_all(&gdi_dir).unwrap();
    std::fs::write(gdi_dir.join("disc.gdi"), gdi_content).unwrap();
    std::fs::write(gdi_dir.join("track01.iso"), &track1).unwrap();
    std::fs::write(gdi_dir.join("track02.raw"), &track2).unwrap();
    std::fs::write(gdi_dir.join("track03.iso"), &track3).unwrap();

    let dat = logiqx_dat(
        "Sega - Dreamcast",
        &[(
            game_name,
            &[
                ("disc.gdi", gdi_content.as_slice()),
                ("track01.iso", track1.as_slice()),
                ("track02.raw", track2.as_slice()),
                ("track03.iso", track3.as_slice()),
            ],
        )],
    );
    let dat_path = staging.join("Sega - Dreamcast.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let chd_path = gdi_chd(&env, &gdi_dir.join("disc.gdi"), "standalone-gdi").await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when
    env.run(&["import-roms", "-u", "skip", chd_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the 3 track ROMs are linked to <game.name>.chd in the system directory
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1);
    let expected_path = system_directory.join(format!("{game_name}.{CHD_EXTENSION}"));
    assert!(
        expected_path.is_file(),
        "missing {}",
        expected_path.display()
    );
    assert_eq!(romfiles[0].path, env.stored_path(&expected_path));

    let mut linked_roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(linked_roms.len(), 3);
    linked_roms.sort_by(|a, b| a.name.cmp(&b.name));
    let linked_names: Vec<&str> = linked_roms.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        linked_names,
        vec!["track01.iso", "track02.raw", "track03.iso"]
    );
    for rom in &linked_roms {
        assert_eq!(rom.romfile_id, Some(romfiles[0].id));
    }

    let rom_refs: Vec<&Rom> = linked_roms.iter().collect();
    CommonRomfile::from_path(&expected_path)
        .unwrap()
        .as_chd()
        .await
        .unwrap()
        .check(&mut env.connection, &env.progress_bar, &None, &rom_refs)
        .await
        .unwrap();

    // with its sheet imported too, the game is complete and check-roms -a checks both files
    let gdi_import_path = env.tmp_directory.join("disc.gdi");
    std::fs::copy(gdi_dir.join("disc.gdi"), &gdi_import_path).unwrap();
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        gdi_import_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(full_games.len(), 1);
    assert_eq!(full_games[0].completion, 2);

    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["check-roms", "-a"]).await.unwrap();
    let output = term.contents();
    assert!(
        output.contains(&format!("\"{game_name}.{CHD_EXTENSION}\" OK")),
        "expected CHD OK in check-roms output, got:\n{output}"
    );
    assert!(
        output.contains("\"disc.gdi\" OK"),
        "expected disc.gdi OK in check-roms output, got:\n{output}"
    );
    for romfile in env.romfiles().await {
        assert!(
            !romfile.path.contains("/Trash/"),
            "trashed romfile after check-roms: {}",
            romfile.path
        );
    }
}
