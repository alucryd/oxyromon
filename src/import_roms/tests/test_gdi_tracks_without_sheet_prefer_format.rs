use crate::test_support::{RecordingTerm, TestEnv};

/// Imports a GDI set's ISO tracks without its sheet, their system preferring
/// `format`, and checks the tracks stay loose.
async fn assert_tracks_not_converted(format: &str) {
    // given
    let (mut env, folder) = TestEnv::with_disc_and_staged_gdi_game("disc.gdi").await;
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", format, system.id).await;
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
        [
            "Dreamcast Game (USA)/track01.iso",
            "Dreamcast Game (USA)/track03.iso",
            "z disc.iso"
        ]
        .map(|name| format!("Test System/{name}"))
    );
    let output = term.contents();
    assert!(
        output.contains(&format!(
            "\"Dreamcast Game (USA)\" is a GDI set, not converted to {format}, skipping"
        )),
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
