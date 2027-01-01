use super::*;
use crate::test_support::CDN_DAT;

const FORMATS: [&str; 2] = ["CHD", "ORE"];
const KEPT: &str = "still holds ROMs that were not converted, keeping it";

/// The files of a CD named `game`, whose second track is the "shared.bin" of them all.
fn cd(game: &str, seed: u8) -> GdiFiles {
    let sheet = format!(
        "FILE \"{game}.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
         FILE \"shared.bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n"
    );
    vec![
        (format!("{game}.cue"), sheet.into_bytes()),
        (format!("{game}.bin"), synthetic_bytes(20 * 2352, seed, 0)),
        ("shared.bin".to_owned(), synthetic_bytes(20 * 2352, 3, 0)),
    ]
}

/// A library of "Alpha" and "Beta", loose CDs that share a track, and its directory.
async fn loose_cds() -> (TestEnv, PathBuf) {
    let cds = [("Alpha", cd("Alpha", 1)), ("Beta", cd("Beta", 2))];
    loose_gdi_sets("never", &cds).await
}

/// Converts "Alpha" alone, then all games: the file `shared` in `directory` stays for
/// "Beta", and goes with it.
async fn assert_kept_until_the_last(
    env: &mut TestEnv,
    directory: &Path,
    shared: &str,
    format: &str,
) {
    // given
    let shared_path = directory.join(shared);
    let extension = format.to_lowercase();
    assert!(shared_path.is_file());

    // when
    let output = convert_all(env, &[format, "--game-exact", "Alpha"]).await;

    // then
    assert!(output.contains(KEPT), "{output}");
    assert!(directory.join(format!("Alpha.{extension}")).is_file());
    assert!(shared_path.is_file());
    assert_all_complete(env).await;

    // when
    convert_all(env, &[format]).await;

    // then
    assert!(directory.join(format!("Beta.{extension}")).is_file());
    assert!(!shared_path.exists());
    assert_all_complete(env).await;
}

#[tokio::test]
async fn test_track_of_two_cds() {
    for format in FORMATS {
        // given
        let (mut env, directory) = loose_cds().await;

        // when, then
        assert_kept_until_the_last(&mut env, &directory, "shared.bin", format).await;
    }
}

/// Cartridges of several files, which go in one ORE each.
#[tokio::test]
async fn test_file_of_two_sets() {
    // given
    let [shared, alpha, beta] = [1, 2, 3].map(|seed| synthetic_bytes(0x8000, seed, 0));
    let alpha = [("Alpha.gb", &*alpha), ("shared.gb", &*shared)];
    let beta = [("Beta.gb", &*beta), ("shared.gb", &*shared)];
    let games: [GameRoms; 2] = [("Alpha", &alpha), ("Beta", &beta)];
    let mut env = TestEnv::new().await;
    env.import_games_dat("Nintendo - Game Boy", "1", &games)
        .await;
    for game in games {
        import_game(&mut env, game).await;
    }
    let system = env.system().await;
    let directory = env.system_directory(&system).await;

    // when, then
    assert_kept_until_the_last(&mut env, &directory, "shared.gb", "ORE").await;
}

#[tokio::test]
async fn test_track_of_a_cd_and_a_gdi_set() {
    for format in FORMATS {
        // given
        let mut set = gdi_files("Beta", BIN_EXTENSION, 2);
        let sheet = String::from_utf8(set[0].1.clone()).unwrap();
        set[0].1 = sheet.replace("Beta 2.raw", "shared.bin").into_bytes();
        let cd = cd("Alpha", 1);
        set[3] = cd[2].clone();
        let (mut env, directory) = loose_gdi_sets("never", &[("Alpha", cd), ("Beta", set)]).await;
        env.move_out_of_folders().await;
        let shared_path = directory.join("shared.bin");

        // when
        let output = convert_all(&mut env, &[format, "--game-exact", "Alpha"]).await;

        // then
        assert!(output.contains(KEPT), "{output}");
        assert!(shared_path.is_file());
        assert_all_complete(&mut env).await;

        // when
        convert_all(&mut env, &["CHD"]).await;

        // then
        assert!(directory.join("Beta.chd").is_file());
        assert!(!shared_path.exists());
        assert_all_complete(&mut env).await;
    }
}

/// The CUE sheet of two CDs in CHDs, or of one in a CHD and a loose one. Each ORE gets the
/// name of the sheet, so the second CD is skipped until `sort-roms` renames the first ORE.
#[tokio::test]
async fn test_sheet_of_two_cds() {
    for is_loose in [false, true] {
        // given
        let (mut env, directory) = chds_of_one_sheet().await;
        if is_loose {
            convert_all(&mut env, &["ORIGINAL", "--game-exact", "Alpha"]).await;
            assert!(directory.join("1.bin").is_file());
        }
        let sheet_path = directory.join("disc.cue");

        // when
        let output = convert_all(&mut env, &["ORE", "--game-exact", "Alpha"]).await;

        // then
        assert!(output.contains(KEPT), "{output}");
        assert!(directory.join("disc.ore").is_file());
        assert!(sheet_path.is_file());
        assert_all_complete(&mut env).await;

        // when
        let output = convert_all(&mut env, &["ORE"]).await;

        // then
        assert!(
            output.contains("disc.ore\" already exists, skipping"),
            "{output}"
        );
        assert!(sheet_path.is_file());
        assert_all_complete(&mut env).await;

        // when
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        convert_all(&mut env, &["ORE"]).await;

        // then
        let names = dir_entry_names(&directory);
        assert_eq!(names, ["Alpha.ore", "disc.ore"].map(str::to_owned).into());
        assert_all_complete(&mut env).await;
    }
}

/// "Beta" is converted while "Alpha" is not, for either reason: "Alpha" keeps its files.
async fn assert_kept_for_alpha(env: &mut TestEnv, directory: &Path, format: &str) {
    let extension = format.to_lowercase();
    assert!(directory.join(format!("Beta.{extension}")).is_file());
    let alpha = cd("Alpha", 1);
    let roms: Vec<_> = alpha
        .iter()
        .filter(|(name, _)| name != "Alpha.bin")
        .map(|(name, data)| ("Alpha", &**name, &**data))
        .collect();
    assert_roms_kept(env, &roms).await;

    // when
    std::fs::write(directory.join("Alpha.bin"), &alpha[1].1).unwrap();
    convert_all(env, &[format]).await;

    // then
    assert!(directory.join(format!("Alpha.{extension}")).is_file());
    assert!(!directory.join("shared.bin").exists());
    assert_all_complete(env).await;
}

#[tokio::test]
async fn test_game_that_fails_its_check() {
    for format in FORMATS {
        // given
        let (mut env, directory) = loose_cds().await;
        env.corrupt(&directory.join("Alpha.bin")).await;

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains("Integrity check failed"), "{output}");
        assert_kept_for_alpha(&mut env, &directory, format).await;
    }
}

/// Another file has the place of the new one, from the start or since the conversion began.
#[tokio::test]
async fn test_game_whose_place_is_taken() {
    for format in FORMATS {
        for is_there_first in [true, false] {
            // given
            let (mut env, directory) = loose_cds().await;
            let path = directory.join(format!("Alpha.{}", format.to_lowercase()));
            let (progress_bar, term) = RecordingTerm::progress_bar();
            env.progress_bar = progress_bar;
            let place = path.clone();
            let put = move || std::fs::write(place, b"other").unwrap();
            if is_there_first {
                put();
            } else {
                term.on_text("Checking", put);
            }

            // when
            env.run(&["convert-roms", "-a", "-f", format])
                .await
                .unwrap();

            // then
            let output = term.contents();
            assert!(output.contains("already exists, skipping"), "{output}");
            assert_eq!(std::fs::read(&path).unwrap(), b"other");
            std::fs::remove_file(&path).unwrap();
            assert_kept_for_alpha(&mut env, &directory, format).await;
        }
    }
}

/// An import converts the game it completes, not the other.
#[tokio::test]
async fn test_import_with_preferred_format() {
    for format in FORMATS {
        // given
        let cds = [("Alpha", cd("Alpha", 1)), ("Beta", cd("Beta", 2))];
        let roms = cds.each_ref().map(|(_, files)| {
            let files = files.iter();
            files
                .map(|(name, data)| (&**name, &**data))
                .collect::<Vec<_>>()
        });
        let games: [GameRoms; 2] = [("Alpha", &roms[0]), ("Beta", &roms[1])];
        let mut env = TestEnv::new().await;
        env.import_games_dat("Test System", "1", &games).await;
        import_game(&mut env, games[0]).await;
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        env.set_string("PREFER_FORMAT", format, system.id).await;

        // when
        import_game(&mut env, games[1]).await;

        // then
        assert_kept_for_alpha(&mut env, &directory, format).await;
    }
}

/// A Wii U title's folder, whether the DAT lists its ticket or not, and a 3DS title's CIA,
/// which the ROMs of two games are linked to: an import gives each game its own.
#[tokio::test]
async fn test_title_of_two_games() {
    let (wii_u, ctr) = ("Test Game (USA) (Update)", "Test Game (USA, Europe)");
    for (dat, title, file) in [
        (CDN_DAT, wii_u, wii_u),
        ("Test System (20261025) (CDN No Ticket).dat", wii_u, wii_u),
        (
            "Test System (20231024) (CIA).dat",
            ctr,
            "Test Game (USA, Europe).cia",
        ),
    ] {
        // given
        let mut env = TestEnv::with_dat(dat).await;
        let path = env.fixture(file).await;
        env.import_roms(&[&path]).await;
        let text = std::fs::read_to_string(env.fixture_source(dat)).unwrap();
        let game = &text[text.find("\t<game ").unwrap()..text.find("</datafile>").unwrap()];
        let games = format!("{}</datafile>", game.replace(title, "Twin"));
        let newer = ("<version>20", "<version>21");
        env.import_dat_replacing(dat, &[("</datafile>", &games), newer])
            .await;
        let roms = find_roms(&mut env.connection).await;
        for rom in roms.iter().filter(|rom| rom.romfile_id.is_none()) {
            let is_same = |other: &&Rom| other.name == rom.name && other.romfile_id.is_some();
            let romfile_id = roms.iter().find(is_same).unwrap().romfile_id;
            update_rom_romfile(&mut env.connection, rom.id, romfile_id).await;
        }
        let system = env.system().await;
        compute_system_completion(&mut env.connection, &env.progress_bar, &system)
            .await
            .unwrap();
        let directory = env.system_directory(&system).await;
        if file == wii_u {
            let ticket = env.fixture_source(wii_u).join("cetk.48");
            std::fs::copy(ticket, directory.join(wii_u).join("cetk.48")).unwrap();
        }
        let mut expected = contents(&directory);

        // when
        let output = convert_all(&mut env, &["ORE", "--game-exact", title]).await;

        // then
        assert!(output.contains(KEPT), "{output}");
        let ore = directory.join(format!("{title}.ore"));
        expected.insert(ore.clone(), std::fs::read(&ore).unwrap());
        assert!(contents(&directory) == expected, "{dat}");
        assert_all_complete(&mut env).await;

        // when
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        convert_all(&mut env, &["ORE"]).await;

        // then
        let paths = env.romfiles().await.into_iter();
        let paths: Vec<PathBuf> = paths.map(|romfile| env.romfile_path(&romfile)).collect();
        assert_eq!(paths, [ore, directory.join("Twin.ore")]);
        assert_all_complete(&mut env).await;
    }
}
