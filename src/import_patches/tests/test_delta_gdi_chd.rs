use super::*;
use crate::test_support::{RecordingTerm, TestEnv, logiqx_dat, synthetic_bytes};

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
    env.import_roms(&[&folder]).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    assert_eq!(env.romfiles().await.len(), 2);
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
async fn the_delta_uses_the_track_as_the_sheet_cuts_it() {
    let mut env = gdi_chd_game().await;
    for name in TRACKS {
        let track = rom(&mut env, name).await;
        let deltas = import_patch(&mut env, &track).await;
        assert_eq!(deltas.len(), 1);
        assert_source(&env, &deltas[0], &track);
    }
}

#[tokio::test]
async fn no_delta_without_the_sheet() {
    let mut env = gdi_chd_game().await;
    let track = rom(&mut env, "high.iso").await;
    let sheet = rom(&mut env, "disc.gdi").await.romfile_id.unwrap();
    let sheet = find_romfile_by_id(&mut env.connection, sheet).await;
    let sheet_path = env.tmp_directory.join("disc.gdi");
    std::fs::rename(env.romfile_path(&sheet), &sheet_path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // its file gone, then its row too
    assert!(import_patch(&mut env, &track).await.is_empty());
    let output = term.contents();
    assert!(output.contains("could not build its delta"), "{output}");
    delete_romfile_by_id(&mut env.connection, sheet.id).await;
    assert!(import_patch(&mut env, &track).await.is_empty());
    let output = term.contents();
    assert!(output.contains("GDI sheet is missing"), "{output}");

    // the sheet back, the same patch gets its delta
    env.import_roms(&[&sheet_path]).await;
    let deltas = import_patch(&mut env, &track).await;
    assert_eq!(deltas.len(), 1);
    assert_source(&env, &deltas[0], &track);
}
