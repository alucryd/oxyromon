use super::*;
use crate::test_support::TestEnv;
use async_graphql::Result;
use tempfile::TempDir;
use tokio::fs;

#[tokio::test]
async fn test_import_rom_source() -> Result<()> {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;

    // when
    // An unknown mode is rejected before the file is even touched.
    let bogus_directory = TempDir::new().unwrap();
    let result = import_rom_source(
        &mut env.connection,
        &env.progress_bar,
        RomSource::Upload {
            filename: "unused".to_string(),
            directory: bogus_directory,
        },
        None,
        Some("bogus"),
    )
    .await;
    assert!(result.is_err());

    // Absent means "first", so the import lands on its own.
    let filename = "Test Game (USA, Europe).rom";
    let directory = TempDir::new().unwrap();
    fs::copy(
        env.fixture_source(filename),
        directory.path().join(filename),
    )
    .await
    .unwrap();
    import_rom_source(
        &mut env.connection,
        &env.progress_bar,
        RomSource::Upload {
            filename: filename.to_string(),
            directory,
        },
        None,
        None,
    )
    .await?;

    // then
    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(1, romfiles.len());

    Ok(())
}
