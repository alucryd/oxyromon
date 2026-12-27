use super::*;
use crate::test_support::TestEnv;

/// An environment whose ROM has an IPS patch, the ROM's id, and the path of
/// the stored patch.
async fn patched_env() -> (TestEnv, String, PathBuf) {
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let input = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&input]).await;
    let system = env.system().await;
    let rom = env.roms_with_romfiles(&system).await[0].id.to_string();
    let ips = env.fixture("Test Game (USA, Europe).ips").await;
    let ips = ips.to_str().unwrap();
    env.run(&["import-patches", ips, "--rom", &rom])
        .await
        .unwrap();
    let stored = stored_patch(&mut env, &rom).await;
    (env, rom, stored)
}

async fn stored_patch(env: &mut TestEnv, rom: &str) -> PathBuf {
    let patches = find_patches_by_rom_id(&mut env.connection, rom.parse().unwrap()).await;
    assert_eq!(patches.len(), 1);
    let row = find_romfile_by_id(&mut env.connection, patches[0].romfile_id).await;
    let path = env.rom_directory.join(row.path);
    assert_eq!(row.size as u64, path.metadata().unwrap().len());
    path
}

#[tokio::test]
async fn a_patch_of_another_format_is_deleted() {
    let (mut env, rom, old) = patched_env().await;
    let bps = env.fixture("Test Game (USA, Europe).bps").await;
    let args = ["import-patches", bps.to_str().unwrap(), "--rom", &rom];
    env.run(&[&args[..], &["--force"]].concat()).await.unwrap();

    let new = stored_patch(&mut env, &rom).await;
    assert_eq!(new, old.with_extension("bps"));
    assert!(!old.exists() && !bps.exists());
}

#[tokio::test]
async fn a_source_replacing_in_place_is_deleted() {
    let (mut env, rom, old) = patched_env().await;
    let ips = env.fixture("Test Game (USA, Europe).ips").await;
    std::fs::write(&ips, b"PATCHbroken").unwrap();
    let args = ["import-patches", ips.to_str().unwrap(), "--rom", &rom];
    env.run(&[&args[..], &["--force"]].concat()).await.unwrap();

    assert_eq!(stored_patch(&mut env, &rom).await, old);
    assert_eq!(std::fs::read(&old).unwrap(), b"PATCHbroken");
    assert!(!ips.exists());
}

#[tokio::test]
async fn the_stored_patch_replacing_itself_stays() {
    let (mut env, rom, old) = patched_env().await;
    let content = std::fs::read(&old).unwrap();
    let args = ["import-patches", old.to_str().unwrap(), "--rom", &rom];
    env.run(&[&args[..], &["--force"]].concat()).await.unwrap();

    assert_eq!(stored_patch(&mut env, &rom).await, old);
    assert_eq!(std::fs::read(&old).unwrap(), content);
}

/// The import is done by then: it goes on with a warning.
#[cfg(unix)]
#[tokio::test]
async fn a_source_that_cannot_be_deleted_is_left() {
    use std::os::unix::fs::PermissionsExt;

    let (mut env, rom, old) = patched_env().await;
    let directory = tempfile::TempDir::new().unwrap();
    let ips = directory.path().join("Test Game (USA, Europe).ips");
    std::fs::write(&ips, b"PATCHbroken").unwrap();
    let permissions = |mode| std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(directory.path(), permissions(0o555)).unwrap();
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let args = ["import-patches", ips.to_str().unwrap(), "--rom", &rom];
    let result = env.run(&[&args[..], &["--force"]].concat()).await;
    let left = ips.exists();
    std::fs::set_permissions(directory.path(), permissions(0o755)).unwrap();

    result.unwrap();
    assert_eq!(stored_patch(&mut env, &rom).await, old);
    assert_eq!(std::fs::read(&old).unwrap(), b"PATCHbroken");
    // root deletes it regardless
    assert_eq!(left, term.contents().contains("Failed to delete"));
}
