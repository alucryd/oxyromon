use super::patch_support::*;
use super::strip_header_support::read_sevenzip_entries;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(PATCHES_DAT).await;
    let (system, rom_id) = import_rom(&mut env).await;
    let xdelta = env.fixture(XDELTA).await;
    import_patch(&mut env, rom_id, &xdelta).await;

    let destination = export(&mut env, &system, "7Z", "destination").await;

    let entries = read_sevenzip_entries(
        &destination.join("Test Game (USA, Europe).7z"),
        &env.tmp_directory.join("extracted"),
    )
    .await;
    assert_eq!(
        entries,
        vec![(
            ROM.to_owned(),
            std::fs::read(env.fixture_source(PATCHED)).unwrap()
        )]
    );
}
