use super::patch_support::*;
use super::strip_header_support::read_zip_entries;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(PATCHES_DAT).await;
    let (system, rom_id) = import_rom(&mut env).await;
    let bps = env.fixture(BPS).await;
    import_patch(&mut env, rom_id, &bps).await;
    // stored as .ips1, the second in the chain
    let ips = write_ips(&env.tmp_directory, "second.ips", 0, 0xAA);
    import_patch(&mut env, rom_id, &ips).await;

    let destination = export(&mut env, &system, "ZIP", "destination").await;

    // the IPS applies to the BPS's output
    let mut expected = std::fs::read(env.fixture_source(PATCHED)).unwrap();
    expected[0] = 0xAA;
    assert_eq!(
        read_zip_entries(&destination.join("Test Game (USA, Europe).zip")),
        vec![(ROM.to_owned(), expected)]
    );
}
