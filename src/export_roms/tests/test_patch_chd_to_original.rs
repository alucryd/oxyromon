use super::patch_support::*;
use crate::test_support::{DAT, TestEnv};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(DAT).await;
    let chd = env.fixture("Test Game (USA, Europe) (ISO).chd").await;
    env.import_roms(&[&chd]).await;
    let system = env.system().await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id;
    let ips = write_ips(&env.tmp_directory, "disc.ips", 0, 0xAA);
    import_patch(&mut env, rom_id, &ips).await;

    let unpatched = env.tmp_directory.join("unpatched");
    std::fs::create_dir_all(&unpatched).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ORIGINAL",
        "-d",
        unpatched.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let destination = export(&mut env, &system.name, "ORIGINAL", "destination").await;

    // patched once out of the CHD
    let iso = "Test Game (USA, Europe) (ISO).iso";
    let mut expected = std::fs::read(unpatched.join(iso)).unwrap();
    assert_ne!(expected[0], 0xAA);
    expected[0] = 0xAA;
    assert_eq!(std::fs::read(destination.join(iso)).unwrap(), expected);
}
