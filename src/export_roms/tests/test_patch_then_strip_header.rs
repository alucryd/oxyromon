use super::patch_support::*;
use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // an IPS made for the headered ROM, writing the first byte after its header
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id;
    let ips = write_ips(&env.tmp_directory, "hack.ips", 16, 0xAA);
    import_patch(&mut env, rom_id, &ips).await;

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ORIGINAL",
        "--patch",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // patched first, then stripped: stripping first would move the IPS's offset
    let mut expected = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    expected[0] = 0xAA;
    assert_eq!(
        std::fs::read(destination.join(EXPORTED_NES_ROM)).unwrap(),
        expected
    );
}
