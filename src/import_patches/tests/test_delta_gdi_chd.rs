use super::*;
use crate::database::{find_games_by_system_id, find_systems, update_rom_romfile};
use crate::test_support::{
    RecordingTerm, TestEnv, chd_sha1, create_cd_chd, logiqx_dat, synthetic_bytes, write_zip,
};

const TRACKS: [&str; 3] = ["low.iso", "audio.raw", "high.iso"];

/// A GDI game in a CHD, its sheet loose, its tracks named in another order than they come.
async fn gdi_chd_game() -> TestEnv {
    let mut env = TestEnv::new().await;
    // track 1 runs right up to track 2, so a CUE/BIN extraction of the CHD gives its last
    // sectors to track 2 as a pregap
    let sheet = b"3\n1 0 4 2048 low.iso 0\n2 450 0 2352 audio.raw 0\n3 45000 4 2048 high.iso 0\n";
    let sizes = [450 * 2048, 16 * 2352, 16 * 2048];
    let tracks: Vec<Vec<u8>> = (1..)
        .zip(sizes)
        .map(|(salt, size)| synthetic_bytes(size, 31, salt))
        .collect();
    let mut files: Vec<(&str, &[u8])> = vec![("disc.gdi", sheet)];
    files.extend(TRACKS.into_iter().zip(tracks.iter().map(Vec::as_slice)));
    let folder = env.tmp_directory.join("staging").join("Game A");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, data) in &files {
        std::fs::write(folder.join(name), data).unwrap();
    }
    let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
    std::fs::write(
        &dat_path,
        logiqx_dat("Sega - Dreamcast", &[("Game A", &files)]),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.store_gdi_game_in_chd(&folder, "Game A").await;
    env
}

async fn rom(env: &mut TestEnv, name: &str) -> Rom {
    let system = env.system().await;
    env.roms_with_romfiles(&system)
        .await
        .into_iter()
        .find(|rom| rom.name == name)
        .unwrap()
}

/// Imports an IPS patch of `track`; returns its deltas.
async fn import_patch(env: &mut TestEnv, track: &Rom) -> Vec<Romfile> {
    let ips = env.fixture("Test Game (USA, Europe).ips").await;
    env.run(&[
        "import-patches",
        ips.to_str().unwrap(),
        "--rom",
        &track.id.to_string(),
    ])
    .await
    .unwrap();
    let patches = find_patches_by_rom_id(&mut env.connection, track.id).await;
    assert_eq!(patches.len(), 1);
    let patch = find_romfile_by_id(&mut env.connection, patches[0].romfile_id).await;
    assert!(env.romfile_path(&patch).is_file());
    find_romfiles_by_parent_id(&mut env.connection, patch.id).await
}

fn assert_source(env: &TestEnv, delta: &Romfile, track: &Rom) {
    let bytes = std::fs::read(env.romfile_path(delta)).unwrap();
    let sha1: String = bytes[16..36].iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(&sha1, track.sha1.as_ref().unwrap(), "{}", track.name);
}

#[tokio::test]
async fn the_delta_uses_the_track_as_the_set_cuts_it() {
    let mut env = gdi_chd_game().await;
    for name in TRACKS {
        let track = rom(&mut env, name).await;
        let deltas = import_patch(&mut env, &track).await;
        assert_eq!(deltas.len(), 1);
        assert_source(&env, &deltas[0], &track);
    }
}

#[tokio::test]
async fn the_delta_uses_the_track_of_a_chd_made_from_a_cue_bin() {
    let (mut env, _) = TestEnv::with_gdi_game_in_cue_bin_chd().await;
    for name in ["track01.bin", "track02.bin", "track03.bin"] {
        let track = rom(&mut env, name).await;
        let deltas = import_patch(&mut env, &track).await;
        assert_eq!(deltas.len(), 1);
        assert_source(&env, &deltas[0], &track);
    }
}

#[tokio::test]
async fn the_delta_needs_no_sheet() {
    for sheet_is in ["damaged", "zipped", "missing"] {
        // given
        let mut env = gdi_chd_game().await;
        let sheet = rom(&mut env, "disc.gdi").await.romfile_id.unwrap();
        let sheet = find_romfile_by_id(&mut env.connection, sheet).await;
        let sheet_path = env.romfile_path(&sheet);
        match sheet_is {
            "damaged" => env.corrupt(&sheet_path).await,
            "zipped" => {
                let zip_path = sheet_path.with_extension("zip");
                let content = std::fs::read(&sheet_path).unwrap();
                write_zip(
                    &zip_path,
                    &[("disc.gdi", &content)],
                    zip::CompressionMethod::Stored,
                );
                std::fs::remove_file(&sheet_path).unwrap();
                let stored_path = env.stored_path(&zip_path);
                let size = zip_path.metadata().unwrap().len();
                update_romfile(
                    &mut env.connection,
                    sheet.id,
                    &stored_path,
                    size,
                    sheet.system_id,
                )
                .await
                .unwrap();
            }
            _ => {
                std::fs::remove_file(&sheet_path).unwrap();
                delete_romfile_by_id(&mut env.connection, sheet.id).await;
            }
        }

        // when, then
        let track = rom(&mut env, "high.iso").await;
        let deltas = import_patch(&mut env, &track).await;
        assert_eq!(deltas.len(), 1, "{sheet_is}");
        assert_source(&env, &deltas[0], &track);
    }
}

#[tokio::test]
async fn no_delta_when_no_track_is_the_rom() {
    // given a CHD one of whose tracks is altered
    let (mut env, folder) = TestEnv::with_gdi_game_in_cue_bin_chd().await;
    let track = rom(&mut env, "track02.bin").await;
    let chd = find_romfile_by_id(&mut env.connection, track.romfile_id.unwrap()).await;
    env.corrupt(&folder.join("track02.bin")).await;
    create_cd_chd(&folder.join("disc.cue"), &env.romfile_path(&chd)).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when, then the patch alone is imported, with a warning
    assert!(import_patch(&mut env, &track).await.is_empty());
    let output = term.contents();
    assert!(
        output.contains("could not build its delta: no track of its CHD is"),
        "{output}"
    );

    // the others still get their delta
    let track = rom(&mut env, "track03.bin").await;
    let deltas = import_patch(&mut env, &track).await;
    assert_eq!(deltas.len(), 1);
    assert_source(&env, &deltas[0], &track);
}

#[tokio::test]
async fn the_delta_uses_a_track_only_a_cue_bin_extraction_gives() {
    let (mut env, _) = TestEnv::with_damaged_gdi_chd(false).await;
    let track = rom(&mut env, "track05.bin").await;
    let deltas = import_patch(&mut env, &track).await;
    assert_eq!(deltas.len(), 1);
    assert_source(&env, &deltas[0], &track);
}

#[tokio::test]
async fn the_warning_tells_the_first_extraction_failed() {
    // given a CHD damaged in the track to patch
    let (mut env, _) = TestEnv::with_damaged_gdi_chd(false).await;
    let track = rom(&mut env, "track04.raw").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when, then
    assert!(import_patch(&mut env, &track).await.is_empty());
    let output = term.contents();
    assert!(
        output.contains("could not build its delta: Failed to extract"),
        "{output}"
    );
}

#[tokio::test]
async fn the_delta_leaves_out_a_disk_the_chd_is_too() {
    let mut env = gdi_chd_game().await;
    let track = rom(&mut env, "high.iso").await;
    let chd = find_romfile_by_id(&mut env.connection, track.romfile_id.unwrap()).await;
    let sha1 = chd_sha1(&env.romfile_path(&chd)).await;
    env.import_game_disk_dat("Software List", &[("gamea", None, &[("cdrom", &sha1)])])
        .await;
    let system = find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|system| system.name == "Software List")
        .unwrap();
    let game = &find_games_by_system_id(&mut env.connection, system.id).await[0];
    let disk = &find_roms_by_game_id_no_parents(&mut env.connection, game.id).await[0];
    update_rom_romfile(&mut env.connection, disk.id, Some(chd.id)).await;

    let deltas = import_patch(&mut env, &track).await;
    assert_eq!(deltas.len(), 1);
    assert_source(&env, &deltas[0], &track);
}
