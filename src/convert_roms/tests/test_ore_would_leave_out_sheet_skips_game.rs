use super::*;
use crate::test_support::{RecordingTerm, TestEnv, synthetic_bytes};

/// Files or ROMs, by name.
type Files = Vec<(String, Vec<u8>)>;

#[derive(Clone, Copy, Debug)]
enum Disc {
    DvdChd,
    CdChd,
    LooseCd,
}

/// A game's ROMs, a disc and `sheets`, and the files they are imported as.
fn game(env: &TestEnv, disc: Disc, name: &str, sheets: &[&str], seed: u8) -> (Files, Files) {
    let tracks: Files = match disc {
        Disc::DvdChd => {
            let mut iso = std::fs::read(env.fixture_source("Test Game (USA).iso")).unwrap();
            // in a run of padding, for each game to have its own
            iso[0xc0000] = seed;
            vec![(format!("{name}.iso"), iso)]
        }
        _ => [1, 2]
            .map(|track| {
                (
                    format!("{name} (Track {track}).bin"),
                    synthetic_bytes(300 * 2352, seed, track),
                )
            })
            .into(),
    };
    let sheets: Files = sheets
        .iter()
        .map(|sheet| {
            let mut text = format!("REM {sheet}\n");
            for (index, (track, _)) in tracks.iter().enumerate() {
                text += &format!(
                    "FILE \"{track}\" BINARY\n  TRACK {:02} AUDIO\n    INDEX 01 00:00:00\n",
                    index + 1
                );
            }
            (sheet.to_string(), text.into_bytes())
        })
        .collect();
    let roms = [tracks.as_slice(), &sheets].concat();
    if matches!(disc, Disc::LooseCd) {
        return (roms.clone(), roms);
    }

    let directory = tempfile::TempDir::new_in(&env.tmp_directory).unwrap();
    for (file, data) in &roms {
        std::fs::write(directory.path().join(file), data).unwrap();
    }
    let chd = directory.path().join("disc.chd");
    match disc {
        Disc::DvdChd => chd_rs::create_dvd(
            &directory.path().join(&tracks[0].0),
            &chd,
            4096,
            [u32::from_be_bytes(*b"zlib"), 0, 0, 0],
            None,
            &mut |_| {},
        ),
        _ => chd_rs::create_cd(
            &directory.path().join(&sheets[0].0),
            &chd,
            8 * chd_rs::CD_FRAME_SIZE,
            [u32::from_be_bytes(*b"cdzl"), 0, 0, 0],
            None,
            &mut |_| {},
        ),
    }
    .unwrap();
    let mut files = sheets;
    files.push((format!("{name}.chd"), std::fs::read(&chd).unwrap()));
    (roms, files)
}

/// Converts to ORE a game on `disc` with `sheets`, and one after it with as
/// many as its ORE holds: without the check, with it, and on import. The first
/// is skipped with a warning naming a sheet, and keeps its files and rows.
async fn assert_skipped(disc: Disc, sheets: &[&str]) {
    let held: &[&str] = match disc {
        Disc::DvdChd => &[],
        _ => &["Game B.cue"],
    };
    for how in ["no check", "check", "import"] {
        // given
        let mut env = TestEnv::new().await;
        let (roms_a, files_a) = game(&env, disc, "Game A", sheets, 1);
        let (roms_b, files_b) = game(&env, disc, "Game B", held, 2);
        let [dat_a, dat_b] = [&roms_a, &roms_b].map(|roms| {
            roms.iter()
                .map(|(name, data)| (name.as_str(), data.as_slice()))
                .collect::<Vec<_>>()
        });
        env.import_games_dat(
            "Test System",
            "20261225",
            &[("Game A", &dat_a), ("Game B", &dat_b)],
        )
        .await;
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        if how == "import" {
            env.set_string("PREFER_FORMAT", "ORE", system.id).await;
        }
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let staging = env.sibling_directory("staging");
        std::fs::create_dir_all(&staging).unwrap();
        for (name, data) in files_a.iter().chain(&files_b) {
            std::fs::write(staging.join(name), data).unwrap();
        }

        // when
        env.import_roms(&[&staging]).await;
        match how {
            "check" => env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap(),
            "no check" => env
                .run(&["convert-roms", "-f", "ORE", "-a", "--no-check"])
                .await
                .unwrap(),
            _ => {}
        }

        // then
        let context = format!("{disc:?}, {sheets:?}, {how}");
        for (name, data) in &files_a {
            let kept = std::fs::read(directory.join(name));
            assert!(kept.is_ok_and(|kept| kept == *data), "{context}: {name}");
        }
        assert!(!directory.join("Game A.ore").exists(), "{context}");
        assert!(directory.join("Game B.ore").is_file(), "{context}");

        let roms = env.roms_with_romfiles(&system).await;
        assert_eq!(roms.len(), roms_a.len() + roms_b.len(), "{context}");
        for rom in roms {
            let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
            let file = match rom.name.starts_with("Game B") {
                true => "Game B.ore",
                false if files_a.iter().any(|(name, _)| *name == rom.name) => &rom.name,
                false => "Game A.chd",
            };
            assert_eq!(
                env.romfile_path(&romfile),
                directory.join(file),
                "{context}: {}",
                rom.name
            );
        }
        let output = term.contents();
        assert!(
            sheets
                .iter()
                .any(|sheet| output.contains(&format!("\"{sheet}\", skipping"))),
            "{context}: {output}"
        );
    }
}

#[tokio::test]
async fn sheet_before_the_iso_of_a_dvd_chd() {
    assert_skipped(Disc::DvdChd, &["Game A.cue"]).await;
}

#[tokio::test]
async fn sheet_after_the_iso_of_a_dvd_chd() {
    assert_skipped(Disc::DvdChd, &["Game A.iso.cue"]).await;
}

#[tokio::test]
async fn two_sheets_beside_a_dvd_chd() {
    assert_skipped(Disc::DvdChd, &["Game A.iso.1.cue", "Game A.iso.2.cue"]).await;
}

#[tokio::test]
async fn two_sheets_beside_a_cd_chd() {
    assert_skipped(Disc::CdChd, &["Game A (1).cue", "Game A (2).cue"]).await;
}

#[tokio::test]
async fn two_sheets_of_a_loose_cd() {
    assert_skipped(Disc::LooseCd, &["Game A (1).cue", "Game A (2).cue"]).await;
}
