use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

fn rom_entry(name: &str, data: &[u8]) -> String {
    let crc = to_hex(&Crc32::digest(data));
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    format!(
        "\t\t<rom name=\"{name}\" size=\"{}\" crc=\"{crc}\" md5=\"{md5}\" sha1=\"{sha1}\" status=\"verified\" />\n",
        data.len()
    )
}

type GameFixture<'a> = (&'a str, &'a [(&'a str, &'a [u8])]);

async fn setup_systems(env: &mut TestEnv) -> (System, System) {
    let system_a_games: &[GameFixture<'_>] = &[
        (
            "Demo 100% Mix",
            &[("Demo 100% Mix.rom", b"system-a-demo-100-percent-mix")],
        ),
        (
            "Demo 100X Mix",
            &[("Demo 100X Mix.rom", b"system-a-demo-100x-mix")],
        ),
        ("Demo_A", &[("Demo_A.rom", b"system-a-demo-underscore-a")]),
        ("DemoXA", &[("DemoXA.rom", b"system-a-demo-xa")]),
        (
            "Demo Incomplete%",
            &[
                ("Demo Incomplete% (1).rom", b"system-a-incomplete-pct-1"),
                ("Demo Incomplete% (2).rom", b"system-a-incomplete-pct-2"),
            ],
        ),
        (
            "Demo IncompleteX",
            &[
                ("Demo IncompleteX (1).rom", b"system-a-incomplete-x-1"),
                ("Demo IncompleteX (2).rom", b"system-a-incomplete-x-2"),
            ],
        ),
    ];
    let system_b_games: &[GameFixture<'_>] = &[(
        "Demo 100% Mix",
        &[("Demo 100% Mix.rom", b"system-b-demo-100-percent-mix")],
    )];

    for (system_name, games) in [("System A", system_a_games), ("System B", system_b_games)] {
        let mut xml = format!(
            "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>{system_name}</name>\n\t\t<description>{system_name}</description>\n\t\t<version>20260101</version>\n\t</header>\n"
        );
        for (game_name, roms) in games {
            xml.push_str(&format!(
                "\t<game name=\"{game_name}\">\n\t\t<description>{game_name}</description>\n"
            ));
            for (rom_name, data) in *roms {
                xml.push_str(&rom_entry(rom_name, data));
            }
            xml.push_str("\t</game>\n");
        }
        xml.push_str("</datafile>\n");
        let dat_path = env.tmp_directory.join(format!("{system_name}.dat"));
        std::fs::write(&dat_path, xml).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }

    // Import all complete games and only the first ROM of each incomplete game.
    let roms_to_import: &[(&str, &[u8])] = &[
        ("Demo 100% Mix.rom", b"system-a-demo-100-percent-mix"),
        ("Demo 100X Mix.rom", b"system-a-demo-100x-mix"),
        ("Demo_A.rom", b"system-a-demo-underscore-a"),
        ("DemoXA.rom", b"system-a-demo-xa"),
        ("Demo Incomplete% (1).rom", b"system-a-incomplete-pct-1"),
        ("Demo IncompleteX (1).rom", b"system-a-incomplete-x-1"),
        (
            "System B Demo 100% Mix.rom",
            b"system-b-demo-100-percent-mix",
        ),
    ];
    let paths: Vec<PathBuf> = roms_to_import
        .iter()
        .map(|(file_name, data)| {
            let path = env.tmp_directory.join(file_name);
            std::fs::write(&path, data).unwrap();
            path
        })
        .collect();
    let path_refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    env.import_roms(&path_refs).await;

    let mut systems = find_systems(&mut env.connection).await;
    let pos_a = systems.iter().position(|s| s.name == "System A").unwrap();
    let system_a = systems.remove(pos_a);
    let pos_b = systems.iter().position(|s| s.name == "System B").unwrap();
    let system_b = systems.remove(pos_b);
    (system_a, system_b)
}

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let (system_a, system_b) = setup_systems(&mut env).await;

    // --game-exact treats '%' literally and scopes to the chosen system
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo 100% Mix",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Demo 100% Mix");
    assert_eq!(games[0].system_id, system_a.id);

    // --game-exact treats '_' literally
    let matches = crate::export_roms::subcommand().get_matches_from([
        "export-roms",
        "-f",
        "ZIP",
        "-d",
        "out",
        "--game-exact",
        "Demo_A",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert_eq!(
        games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["Demo_A"]
    );

    // --game-exact is case-sensitive and never falls back to all games
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "--game-exact",
        "demo 100% mix",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert!(games.is_empty());

    // Missing exact title selects nothing and reports no matching games
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "--game-exact",
        "No Such Game",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert!(games.is_empty());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    print_no_matching_games(&mut env.connection, &progress_bar, &matches, system_a.id).await;
    assert!(term.contents().contains("No matching games found"));

    // Incomplete exact title selects nothing and counts only exact incomplete matches
    // (not the wildcard lookalike "Demo IncompleteX"), even when repeated
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "--game-exact",
        "Demo Incomplete%",
        "--game-exact",
        "Demo Incomplete%",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert!(games.is_empty());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    print_no_matching_games(&mut env.connection, &progress_bar, &matches, system_a.id).await;
    assert!(
        term.contents()
            .contains("No matching complete games found, 1 incomplete game(s) match"),
        "unexpected warning: {}",
        term.contents()
    );

    // Wrong-case incomplete title does not count as an incomplete match
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "--game-exact",
        "demo incomplete%",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert!(games.is_empty());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    print_no_matching_games(&mut env.connection, &progress_bar, &matches, system_a.id).await;
    assert!(
        term.contents().contains("No matching games found"),
        "unexpected warning: {}",
        term.contents()
    );

    // Repeated --game-exact deduplicates by game ID
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "--game-exact",
        "Demo 100% Mix",
        "--game-exact",
        "Demo_A",
        "--game-exact",
        "Demo 100% Mix",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert_eq!(
        games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["Demo 100% Mix", "Demo_A"]
    );

    // Existing --game still uses SQL LIKE wildcards
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "-g",
        "Demo 100% Mix",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert_eq!(
        games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["Demo 100% Mix", "Demo 100X Mix"]
    );

    // No selector still returns all complete games of the chosen system, and
    // print_no_matching_games stays quiet when no game selector was passed
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
    ]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert_eq!(
        games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["Demo 100% Mix", "Demo 100X Mix", "DemoXA", "Demo_A"]
    );
    let (progress_bar, term) = RecordingTerm::progress_bar();
    print_no_matching_games(&mut env.connection, &progress_bar, &matches, system_a.id).await;
    assert!(term.contents().is_empty());

    // System B only sees its own complete game
    let matches = crate::convert_roms::subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "--game-exact",
        "Demo 100% Mix",
    ]);
    let games = select_games(&mut env.connection, &matches, system_b.id)
        .await
        .unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].system_id, system_b.id);

    // Parser rejects combining --game and --game-exact on both commands
    assert!(
        crate::convert_roms::subcommand()
            .try_get_matches_from([
                "convert-roms",
                "-f",
                "ZIP",
                "-g",
                "Demo%",
                "--game-exact",
                "Demo 100% Mix",
            ])
            .is_err()
    );
    assert!(
        crate::export_roms::subcommand()
            .try_get_matches_from([
                "export-roms",
                "-f",
                "ZIP",
                "-d",
                "out",
                "--game",
                "Demo%",
                "--game-exact",
                "Demo 100% Mix",
            ])
            .is_err()
    );

    // Commands that do not declare --game-exact (check-roms) still work with shared helpers
    let matches =
        crate::check_roms::subcommand().get_matches_from(["check-roms", "-g", "No Such Game"]);
    let games = select_games(&mut env.connection, &matches, system_a.id)
        .await
        .unwrap();
    assert!(games.is_empty());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    print_no_matching_games(&mut env.connection, &progress_bar, &matches, system_a.id).await;
    assert!(term.contents().contains("No matching games found"));
}
