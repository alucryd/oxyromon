use crate::test_support::TestEnv;

/// Checks a GDI game whose CHD can only be extracted to CUE/BIN, its DAT listing
/// the damaged track as that extraction cuts it when `is_cut`. Returns whether
/// the CHD is trashed.
async fn is_trashed(is_cut: bool) -> bool {
    let (mut env, game) = TestEnv::with_damaged_gdi_chd(is_cut).await;

    env.run(&["check-roms", "-a"]).await.unwrap();

    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let sheet = romfiles.iter().find(|rf| rf.id == game.gdi_romfile_id);
    assert!(!sheet.unwrap().path.contains("/Trash/"));
    let chd = romfiles.iter().find(|rf| rf.id == game.chd_romfile_id);
    chd.unwrap().path.contains("/Trash/")
}

#[tokio::test]
async fn test_damage_outside_the_tracks() {
    assert!(!is_trashed(true).await);
}

#[tokio::test]
async fn test_damage_in_a_track() {
    assert!(is_trashed(false).await);
}
