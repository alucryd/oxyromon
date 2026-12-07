use super::*;
use crate::test_support::TestEnv;

/// A one-game DAT whose system name, game name, or ROM name in the
/// otherwise legitimate game "Test Game (USA, Europe)", is the crafted one.
fn dat(system_name: &str, game_name: &str, rom_name: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>{system_name}</name>
		<description>{system_name}</description>
		<version>20261203</version>
		<date>20261203</date>
		<author>GLaDOS</author>
		<url>localhost</url>
	</header>
	<game name="{game_name}">
		<description>{game_name}</description>
		<rom name="{rom_name}" size="256" crc="cc721e14"
			md5="c1fe7a7ed317bd069b0cb7bdbc40be01" sha1="4b3e49f0f22c7ce5f1eb7c30a2bbd6fb4fdc6f3d"
			status="verified" />
	</game>
</datafile>"#
    )
}

#[tokio::test]
async fn test() {
    // given system names that would climb out of, or replace, the ROM
    // directory: the name itself becomes a directory under it
    for system_name in ["../Escape", "..\\Escape", "/Escape", "a/../../Escape"] {
        let mut env = TestEnv::new().await;
        let dat_path = env.tmp_directory.join("system-escape.dat");
        std::fs::write(&dat_path, dat(system_name, "Test Game", "game.rom")).unwrap();
        let (datfile_xml, detector_xml) = parse_dat(&env.progress_bar, &dat_path, false)
            .await
            .unwrap();

        // when the DAT is imported
        let result = import_dat(
            &mut env.connection,
            &env.progress_bar,
            &datfile_xml,
            &detector_xml,
            None,
            None,
            false,
            false,
        )
        .await;

        // then the import is refused, naming the offender
        let err = format!("{:#}", result.unwrap_err());
        assert!(err.contains(system_name), "{err}");

        // and no system is persisted: the check precedes the transaction
        assert!(find_systems(&mut env.connection).await.is_empty());

        // and nothing was written outside the ROM directory
        assert!(!env.rom_directory.join("Escape").exists());
    }

    // given names that would climb out of, or replace, the system directory
    let legitimate = "Test Game (USA, Europe)";
    let cases = [
        (legitimate, "../evil.rom"),
        (legitimate, "a/../../evil.rom"),
        (legitimate, "/abs/evil.rom"),
        (legitimate, "..\\evil.rom"),
        ("../Escape", "game.rom"),
        ("..\\Escape", "game.rom"),
        ("/Escape", "game.rom"),
    ];
    for (game_name, rom_name) in cases {
        let mut env = TestEnv::new().await;
        let dat_path = env.tmp_directory.join("traversal.dat");
        std::fs::write(&dat_path, dat("Test System", game_name, rom_name)).unwrap();
        let (datfile_xml, detector_xml) = parse_dat(&env.progress_bar, &dat_path, false)
            .await
            .unwrap();

        // when the DAT is imported
        let result = import_dat(
            &mut env.connection,
            &env.progress_bar,
            &datfile_xml,
            &detector_xml,
            None,
            None,
            false,
            false,
        )
        .await;

        // then the import is refused, naming the offender, a ROM's `\`
        // read as the `/` it separates folders with
        let err = format!("{:#}", result.unwrap_err());
        assert!(
            err.contains(&if game_name == legitimate {
                rom_name.replace('\\', "/")
            } else {
                game_name.to_owned()
            }),
            "{err}"
        );

        // and nothing is persisted, the transaction being rolled back
        assert!(find_systems(&mut env.connection).await.is_empty());
        assert!(find_games(&mut env.connection).await.is_empty());
        assert!(find_roms(&mut env.connection).await.is_empty());

        // and nothing was written outside the ROM directory
        assert!(!env.rom_directory.join("Escape").exists());
        assert!(!env.rom_directory.join("evil.rom").exists());
    }

    // given a DAT whose ROM names a JB subfolder, as IRD imports store them
    let mut env = TestEnv::new().await;
    let dat_path = env.tmp_directory.join("subfolder.dat");
    std::fs::write(
        &dat_path,
        dat(
            "Test System",
            legitimate,
            "Subfolder/Game (USA, Europe).rom",
        ),
    )
    .unwrap();
    let (datfile_xml, detector_xml) = parse_dat(&env.progress_bar, &dat_path, false)
        .await
        .unwrap();

    // when it is imported
    import_dat(
        &mut env.connection,
        &env.progress_bar,
        &datfile_xml,
        &detector_xml,
        None,
        None,
        false,
        false,
    )
    .await
    .unwrap();

    // then the subfolder name survives: only traversal is refused
    let roms = find_roms(&mut env.connection).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(
        roms.first().unwrap().name,
        "Subfolder/Game (USA, Europe).rom"
    );
}
