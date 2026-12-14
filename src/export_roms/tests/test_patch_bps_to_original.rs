use super::patch_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(PATCHES_DAT).await;
    let (system, rom_id) = import_rom(&mut env).await;
    let romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&romfile);
    let bps = env.fixture(BPS).await;
    import_patch(&mut env, rom_id, &bps).await;
    let original = std::fs::read(&library_path).unwrap();

    let destination = export(&mut env, &system, "ORIGINAL", "destination").await;

    // under the ROM's own name, a drop-in for the original
    assert_eq!(
        std::fs::read(destination.join(ROM)).unwrap(),
        std::fs::read(env.fixture_source(PATCHED)).unwrap()
    );
    assert_eq!(std::fs::read(&library_path).unwrap(), original);
}
