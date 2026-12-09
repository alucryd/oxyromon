use crate::database::find_romfiles_by_system_id;
use crate::test_support::{TestEnv, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let zip_fixture = env.fixture("Test Game (USA, Europe).rom.zip").await;
    env.import_roms(&[&zip_fixture]).await;

    let romfile = env.single_romfile().await;
    let archive_path = env.romfile_path(&romfile);
    let rom_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();

    // Rewrite archive with the valid member plus an extra rogue duplicate `junk/<name>`
    write_zip(
        &archive_path,
        &[
            ("Test Game (USA, Europe).rom", &rom_bytes),
            ("junk/Test Game (USA, Europe).rom", &rom_bytes),
        ],
        CompressionMethod::Stored,
    );

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    let romfiles_after = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles_after.len(), 1);
    assert!(
        romfiles_after[0].path.contains("Trash"),
        "rogue duplicate entry in non-arcade archive must fail check-roms"
    );
}
