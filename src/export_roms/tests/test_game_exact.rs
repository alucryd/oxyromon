use super::*;
use crate::crc32::Crc32;
use crate::test_support::TestEnv;
use digest::Digest;
use md5::Md5;
use sha1::Sha1;
use std::path::Path;

fn rom_entry(name: &str, data: &[u8]) -> String {
    let crc = to_hex(&Crc32::digest(data));
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    format!(
        "\t\t<rom name=\"{name}\" size=\"{}\" crc=\"{crc}\" md5=\"{md5}\" sha1=\"{sha1}\" status=\"verified\" />\n",
        data.len()
    )
}

async fn setup_env() -> TestEnv {
    let mut env = TestEnv::new().await;
    let system_a_games: &[(&str, &[u8])] = &[
        ("Demo 100% Mix", b"export-system-a-demo-100-percent-mix"),
        ("Demo 100X Mix", b"export-system-a-demo-100x-mix"),
        ("Demo_A", b"export-system-a-demo-underscore-a"),
        ("DemoXA", b"export-system-a-demo-xa"),
    ];
    let system_b_games: &[(&str, &[u8])] =
        &[("Demo 100% Mix", b"export-system-b-demo-100-percent-mix")];

    let mut rom_paths = Vec::new();
    for (system_name, games) in [("System A", system_a_games), ("System B", system_b_games)] {
        let mut xml = format!(
            "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>{system_name}</name>\n\t\t<description>{system_name}</description>\n\t\t<version>20260101</version>\n\t</header>\n"
        );
        for (game_name, data) in games {
            let rom_name = format!("{game_name}.rom");
            xml.push_str(&format!(
                "\t<game name=\"{game_name}\">\n\t\t<description>{game_name}</description>\n{}\t</game>\n",
                rom_entry(&rom_name, data)
            ));
            let file_path = env
                .tmp_directory
                .join(format!("{system_name} - {rom_name}"));
            std::fs::write(&file_path, data).unwrap();
            rom_paths.push(file_path);
        }
        xml.push_str("</datafile>\n");
        let dat_path = env.tmp_directory.join(format!("{system_name}.dat"));
        std::fs::write(&dat_path, xml).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }

    let path_refs: Vec<&Path> = rom_paths.iter().map(PathBuf::as_path).collect();
    env.import_roms(&path_refs).await;
    env
}

#[tokio::test]
async fn test() {
    // given two systems with wildcard-lookalike titles
    let mut env = setup_env().await;

    let destination = env.tmp_directory.join("destination");
    create_directory(&env.progress_bar, &destination, true)
        .await
        .unwrap();

    // when exporting only "Demo 100% Mix" from System A via --game-exact
    let matches = subcommand().get_matches_from([
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo 100% Mix",
        "-d",
        destination.to_str().unwrap(),
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // then only "Demo 100% Mix.zip" is written
    let exported: Vec<String> = std::fs::read_dir(&destination)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(exported, ["Demo 100% Mix.zip"]);

    // and repeated --game-exact exports each named title literally (leaving lookalikes out)
    let multi_destination = env.tmp_directory.join("multi-destination");
    create_directory(&env.progress_bar, &multi_destination, true)
        .await
        .unwrap();
    let matches = subcommand().get_matches_from([
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo 100% Mix",
        "--game-exact",
        "Demo_A",
        "-d",
        multi_destination.to_str().unwrap(),
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    let mut multi_exported: Vec<String> = std::fs::read_dir(&multi_destination)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    multi_exported.sort();
    assert_eq!(multi_exported, ["Demo 100% Mix.zip", "Demo_A.zip"]);

    // and --1g1r still filters exact selections
    let system_a = find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|s| s.name == "System A")
        .unwrap();
    let one_region_game = find_full_game_by_exact_name_and_system_id(
        &mut env.connection,
        "Demo 100% Mix",
        system_a.id,
    )
    .await
    .unwrap();
    one_region_game
        .update_sorting(&mut env.connection, Sorting::OneRegion)
        .await;

    let one_g1r_match = env.tmp_directory.join("1g1r-match");
    create_directory(&env.progress_bar, &one_g1r_match, true)
        .await
        .unwrap();
    let matches = subcommand().get_matches_from([
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--1g1r",
        "--game-exact",
        "Demo 100% Mix",
        "-d",
        one_g1r_match.to_str().unwrap(),
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    let exported_1g1r: Vec<String> = std::fs::read_dir(&one_g1r_match)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(exported_1g1r, ["Demo 100% Mix.zip"]);

    let one_g1r_filtered = env.tmp_directory.join("1g1r-filtered");
    create_directory(&env.progress_bar, &one_g1r_filtered, true)
        .await
        .unwrap();
    let matches = subcommand().get_matches_from([
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--1g1r",
        "--game-exact",
        "Demo_A",
        "-d",
        one_g1r_filtered.to_str().unwrap(),
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    assert_eq!(std::fs::read_dir(&one_g1r_filtered).unwrap().count(), 0);

    // and a non-matching --game-exact exports nothing
    let empty_destination = env.tmp_directory.join("empty-destination");
    create_directory(&env.progress_bar, &empty_destination, true)
        .await
        .unwrap();
    let matches = subcommand().get_matches_from([
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo 100% Missing",
        "-d",
        empty_destination.to_str().unwrap(),
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    assert_eq!(std::fs::read_dir(&empty_destination).unwrap().count(), 0);
}
