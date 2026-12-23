use crate::test_support::TestEnv;

const DAT: &str = "Test System (20200721).dat";

#[tokio::test]
async fn test() {
    // given a ROM imported into its game's folder, "trash", which is not the
    // trash, and another system listing the same ROM
    let mut env = TestEnv::new().await;
    env.import_dat_replacing(
        DAT,
        &[(
            "<rom name=\"Test Game (USA, Europe).rom\"",
            "<rom name=\"trash/Test Game (USA, Europe).rom\"",
        )],
    )
    .await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("trash"), "{}", romfile.path);
    let system = env.system().await;
    env.import_dat_replacing(
        DAT,
        &[(
            &format!("<name>{}</name>", system.name),
            "<name>Other System</name>",
        )],
    )
    .await;
    let library = env.rom_directory.clone();

    // when, then
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
