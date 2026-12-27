use super::*;
use crate::test_support::TestEnv;
use std::os::unix::fs::PermissionsExt;

/// Imports a recipe, then another with its file in another folder, while the
/// stored file's folder, or the given one's, is read-only. Gives the import's
/// outcome, the old file, the source, and the path stored.
async fn replace(old_read_only: bool) -> (TestEnv, Result<()>, [PathBuf; 3]) {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    let args = ["import-patches", "--force", path.to_str().unwrap()];
    write_payload(&path);
    env.run(&args).await.unwrap();
    let old = stored(&mut env).await;

    let given = write_payload(&path);
    let folder = path.with_extension("");
    std::fs::create_dir(folder.join("music")).unwrap();
    let source = folder.join("music/voice.bin");
    std::fs::rename(given, &source).unwrap();
    write_recipe(&env, &text.replace("sound/voice.bin", "music/voice.bin"));
    let read_only = if old_read_only { &old } else { &source };
    let read_only = read_only.parent().unwrap().to_path_buf();
    let set_mode = |mode| {
        // gone when emptied, by root whom a mode does not stop
        let _ = std::fs::set_permissions(&read_only, std::fs::Permissions::from_mode(mode));
    };
    set_mode(0o555);
    let result = env.run(&args).await;
    set_mode(0o755);
    let new = stored(&mut env).await;
    (env, result, [old, source, new])
}

async fn stored(env: &mut TestEnv) -> PathBuf {
    let system = env.system().await;
    let files = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    let file = files.iter().find(|f| f.parent_id.is_some()).unwrap();
    env.rom_directory.join(&file.path)
}

/// Whether a mode does not stop this user, root.
fn ignores_modes() -> bool {
    let directory = tempfile::TempDir::new().unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    std::fs::write(directory.path().join("file"), "").is_ok()
}

/// The import is done by then: the file is left.
#[tokio::test]
async fn a_source() {
    let (_env, result, [old, source, new]) = replace(false).await;
    result.unwrap();
    assert!(new.ends_with("music/voice.bin"));
    assert_eq!(std::fs::read(new).unwrap(), [2; 900]);
    assert!(!old.exists());
    assert_eq!(source.exists(), !ignores_modes());
}

/// A stored file that cannot be moved away fails the import, which changes
/// nothing.
#[tokio::test]
async fn a_stored_file() {
    if ignores_modes() {
        return;
    }
    let (_env, result, [old, source, new]) = replace(true).await;
    let error = result.unwrap_err();
    assert!(format!("{error:#}").contains("Failed to move"), "{error:#}");
    assert_eq!(new, old);
    assert!(old.is_file() && source.is_file());
    let folder = old.parent().unwrap().parent().unwrap();
    assert!(!folder.join("music").exists());
}
