use super::*;
use crate::test_support::TestEnv;

/// The patch name is stored in the database as text: a patch whose name
/// is not valid UTF-8 fails with a clear error, stores nothing, and is
/// left where it is.
#[cfg(unix)]
#[tokio::test]
async fn test() {
    use std::os::unix::ffi::OsStrExt;

    // given: an imported ROM and a patch whose name is not valid UTF-8
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    let system = env.system().await;
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    let rom = roms.first().unwrap();

    let bytes = tokio::fs::read(env.fixture_source("Test Game (USA, Europe).bps"))
        .await
        .unwrap();
    let bad_path = env
        .tmp_directory
        .join(std::ffi::OsStr::from_bytes(b"\xff\xfe.bps"));
    tokio::fs::write(&bad_path, &bytes).await.unwrap();

    // when: the import fails instead of panicking
    let result = import_patch(
        &mut env.connection,
        &env.progress_bar,
        &bad_path,
        &PatchType::Bps,
        false,
        false,
        Some(rom.id),
    )
    .await;

    // then: a clear error, no patch stored, and the file untouched
    let error = result.expect_err("a name that is not valid UTF-8 cannot be stored");
    assert!(
        format!("{error:#}").contains("not valid UTF-8"),
        "unexpected error: {error:#}"
    );
    let patches = find_patches_by_rom_id(&mut env.connection, rom.id).await;
    assert!(patches.is_empty(), "nothing must be stored");
    assert!(bad_path.exists(), "the patch is left where it is");
}
