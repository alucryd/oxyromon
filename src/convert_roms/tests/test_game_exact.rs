use super::*;
use crate::crc32::Crc32;
use crate::test_support::{TestEnv, snapshot};
use digest::Digest;
use md5::Md5;
use sha1::Sha1;

fn rom_entry(name: &str, data: &[u8]) -> String {
    let crc = to_hex(&Crc32::digest(data));
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    format!(
        "\t\t<rom name=\"{name}\" size=\"{}\" crc=\"{crc}\" md5=\"{md5}\" sha1=\"{sha1}\" status=\"verified\" />\n",
        data.len()
    )
}

async fn setup_env() -> (TestEnv, System, System) {
    let mut env = TestEnv::new().await;
    let system_a_games: &[(&str, &[u8])] = &[
        ("Demo 100% Mix", b"convert-system-a-demo-100-percent-mix"),
        ("Demo 100X Mix", b"convert-system-a-demo-100x-mix"),
        ("Demo_A", b"convert-system-a-demo-underscore-a"),
        ("DemoXA", b"convert-system-a-demo-xa"),
    ];
    let system_b_games: &[(&str, &[u8])] =
        &[("Demo 100% Mix", b"convert-system-b-demo-100-percent-mix")];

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

    let mut systems = find_systems(&mut env.connection).await;
    let pos_a = systems.iter().position(|s| s.name == "System A").unwrap();
    let system_a = systems.remove(pos_a);
    let pos_b = systems.iter().position(|s| s.name == "System B").unwrap();
    let system_b = systems.remove(pos_b);
    (env, system_a, system_b)
}

#[tokio::test]
async fn test() {
    // given two systems with wildcard-lookalike titles
    let (mut env, system_a, system_b) = setup_env().await;
    let system_a_dir = env.system_directory(&system_a).await;
    let system_b_dir = env.system_directory(&system_b).await;

    // when converting only "Demo 100% Mix" in System A via --game-exact
    let matches = subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo 100% Mix",
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // then only System A's "Demo 100% Mix" became a ZIP; lookalikes and System B stayed .rom
    let mut paths_a: Vec<String> = find_romfiles_by_system_id(&mut env.connection, system_a.id)
        .await
        .into_iter()
        .map(|rf| rf.path)
        .collect();
    paths_a.sort();
    assert_eq!(
        paths_a,
        [
            env.stored_path(&system_a_dir.join("Demo 100% Mix.zip")),
            env.stored_path(&system_a_dir.join("Demo 100X Mix.rom")),
            env.stored_path(&system_a_dir.join("DemoXA.rom")),
            env.stored_path(&system_a_dir.join("Demo_A.rom")),
        ]
    );
    let paths_b: Vec<String> = find_romfiles_by_system_id(&mut env.connection, system_b.id)
        .await
        .into_iter()
        .map(|rf| rf.path)
        .collect();
    assert_eq!(
        paths_b,
        [env.stored_path(&system_b_dir.join("Demo 100% Mix.rom"))]
    );

    // and --game-exact treats '_' literally too, leaving DemoXA untouched
    let matches = subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo_A",
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    let mut paths_a: Vec<String> = find_romfiles_by_system_id(&mut env.connection, system_a.id)
        .await
        .into_iter()
        .map(|rf| rf.path)
        .collect();
    paths_a.sort();
    assert_eq!(
        paths_a,
        [
            env.stored_path(&system_a_dir.join("Demo 100% Mix.zip")),
            env.stored_path(&system_a_dir.join("Demo 100X Mix.rom")),
            env.stored_path(&system_a_dir.join("DemoXA.rom")),
            env.stored_path(&system_a_dir.join("Demo_A.zip")),
        ]
    );

    // and a non-matching --game-exact performs no conversions at all
    let before = snapshot(&env.rom_directory);
    let matches = subcommand().get_matches_from([
        "convert-roms",
        "-f",
        "ZIP",
        "-s",
        "System A",
        "--game-exact",
        "Demo 100% Missing",
    ]);
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    assert_eq!(snapshot(&env.rom_directory), before);
}
