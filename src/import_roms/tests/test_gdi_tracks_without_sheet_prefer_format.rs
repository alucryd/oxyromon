use crate::test_support::{RecordingTerm, SyntheticGdiSpec, TestEnv};

const GAME: &str = "Dreamcast Game (USA)";

/// Imports a GDI set's ISO tracks without its sheet, their system preferring
/// `format`, and checks the tracks stay loose.
async fn assert_tracks_not_converted(format: &str) {
    // given
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: GAME,
            data_ext: "iso",
            data_sector_size: 2048,
            seed: 67,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", format, system.id).await;
    let folder = &set.games[0].folder;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.import_roms(&[&folder.join("track01.iso"), &folder.join("track03.iso")])
        .await;

    // then
    let mut paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        ["track01.iso", "track03.iso"].map(|name| format!("Sega - Dreamcast/{GAME}/{name}"))
    );
    let output = term.contents();
    assert!(
        output.contains(&format!("not converted to {format}, skipping")),
        "{output}"
    );
    assert!(!output.contains("Auto-conversion"), "{output}");
}

#[tokio::test]
async fn test_chd() {
    assert_tracks_not_converted("CHD").await;
}

#[tokio::test]
async fn test_cso() {
    assert_tracks_not_converted("CSO").await;
}

#[tokio::test]
async fn test_ore() {
    assert_tracks_not_converted("ORE").await;
}

#[tokio::test]
async fn test_rvz() {
    assert_tracks_not_converted("RVZ").await;
}

#[tokio::test]
async fn test_zso() {
    assert_tracks_not_converted("ZSO").await;
}
