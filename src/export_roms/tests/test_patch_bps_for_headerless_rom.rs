use super::patch_support::*;
use super::strip_header_support::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // the library keeps the headered ROM, the BPS was made for the headerless one
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id;
    let bps = env.fixture(BPS).await;
    import_patch(&mut env, rom_id, &bps).await;
    let patch =
        crate::database::find_patches_by_rom_id(&mut env.connection, rom_id).await[0].romfile_id;
    let deltas = crate::database::find_romfiles_by_parent_id(&mut env.connection, patch).await;
    assert_eq!(deltas.len(), 1);
    assert!(env.rom_directory.join(&deltas[0].path).is_file());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    let destination = export(&mut env, &system.name, "ORIGINAL", "destination").await;

    assert_eq!(
        std::fs::read(destination.join(EXPORTED_NES_ROM)).unwrap(),
        std::fs::read(env.fixture_source(PATCHED)).unwrap()
    );
    assert!(
        term.contents().contains("without its header"),
        "{}",
        term.contents()
    );
}
