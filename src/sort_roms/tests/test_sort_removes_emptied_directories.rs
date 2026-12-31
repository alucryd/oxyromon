use super::*;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";

/// Sorts the library, which says nothing of the directories it deletes, and
/// returns the system's folder.
async fn sort(env: &mut TestEnv, term: &RecordingTerm) -> PathBuf {
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let output = term.contents();
    assert!(!output.contains("Deleting"), "{output}");
    let system = env.system().await;
    env.system_directory(&system).await
}

fn assert_entries(directory: &Path, expected: &[&str]) {
    let expected = expected.iter().map(ToString::to_string).collect();
    assert_eq!(dir_entry_names(directory), expected);
}

#[tokio::test]
async fn test_nested() {
    let (mut env, term) = library(&[(ALPHA, "a", "Old/Deep/1.rom")]).await;
    let system_directory = sort(&mut env, &term).await;
    assert_entries(&system_directory, &["1.rom"]);
}

#[tokio::test]
async fn test_trash() {
    let (mut env, term) = library(&[(ALPHA, "a", "Trash/1.rom")]).await;
    let system_directory = sort(&mut env, &term).await;
    assert_entries(&system_directory, &["1.rom"]);
}

/// The second game gets the first one's file, which has the same bytes: its own
/// stays in its folder, and only its patch leaves one empty.
#[tokio::test]
async fn test_equal_file() {
    // given
    let (mut env, term) = library(&[(ALPHA, "a", "1.rom"), (BETA, "a", "Old/1.rom")]).await;
    add_patches(&mut env, &[(BETA, "Patches/Deep/1.ips")]).await;

    // when
    let system_directory = sort(&mut env, &term).await;

    // then
    assert_places(&mut env, &[(ALPHA, "1.rom"), (BETA, "1.rom")]).await;
    assert_entries(&system_directory, &["1.ips", "1.rom", "Old"]);
    assert_entries(&system_directory.join("Old"), &["1.rom"]);
}

#[tokio::test]
async fn test_hidden_file() {
    // given
    let (mut env, term) = library(&[(ALPHA, "a", "Old/Deep/1.rom")]).await;
    let system = env.system().await;
    let old = env.system_directory(&system).await.join("Old");
    std::fs::write(old.join(".hidden"), b"").unwrap();

    // when
    sort(&mut env, &term).await;

    // then
    assert_entries(&old, &[".hidden"]);
}

/// The folder a system with a `ROM_DIRECTORY` of its own had under another name
/// is in neither its present folder nor the global `ROM_DIRECTORY`.
#[tokio::test]
async fn test_former_system_folder() {
    // given
    let (mut env, term) = library(&[(ALPHA, "a", "1.rom")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let rom_directory = env.sibling_directory("system");
    std::fs::rename(system_directory, rom_directory.join("Former")).unwrap();
    env.set_system_rom_directory(&system, &rom_directory).await;
    let id = env.single_romfile().await.id;
    update_romfile(&mut env.connection, id, "Former/1.rom", 1, Some(system.id))
        .await
        .unwrap();

    // when
    let system_directory = sort(&mut env, &term).await;

    // then
    assert_entries(&system_directory, &["1.rom"]);
    assert_entries(&rom_directory, &["Test System"]);
}

#[cfg(unix)]
#[tokio::test]
async fn test_symlink() {
    // given two games in directories that are symlinks, one with another file
    let (mut env, term) = library(&[(ALPHA, "a", "Old/1.rom"), (BETA, "b", "Used/2.rom")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let targets = env.sibling_directory("targets");
    for name in ["Old", "Used"] {
        std::fs::rename(system_directory.join(name), targets.join(name)).unwrap();
        std::os::unix::fs::symlink(targets.join(name), system_directory.join(name)).unwrap();
    }
    std::fs::write(targets.join("Used/other.rom"), b"other").unwrap();
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;

    // when
    sort(&mut env, &term).await;

    // then both symlinks stay, the one to an empty directory too
    assert!(system_directory.join("Old").is_symlink());
    assert_entries(&targets, &["Old", "Used"]);
    assert_entries(&system_directory.join("Used"), &["other.rom"]);
}

/// Sorts beside a clone stub's record behind a symlink to `target`: the record
/// goes, and the symlink stays.
#[cfg(unix)]
async fn assert_symlink_of_a_stub_stays(target: &Path) {
    // given
    let (mut env, term) = library(&[(ALPHA, "a", "1.rom")]).await;
    let system = env.system().await;
    let link = env.system_directory(&system).await.join("Old");
    std::os::unix::fs::symlink(target, &link).unwrap();
    let path = env.stored_path(&link.join("clone.zip"));
    create_romfile(
        &mut env.connection,
        &path,
        22,
        RomfileType::Stub,
        Some(system.id),
    )
    .await
    .unwrap();

    // when
    sort(&mut env, &term).await;

    // then
    assert_eq!(env.romfiles().await.len(), 1);
    assert!(link.is_symlink());
}

/// As when the disk it is on is not there.
#[cfg(unix)]
#[tokio::test]
async fn test_clone_stub_behind_a_broken_symlink() {
    assert_symlink_of_a_stub_stays(Path::new("gone")).await;
}

/// The second one can be listed, but not entered.
#[cfg(unix)]
#[tokio::test]
async fn test_clone_stub_in_an_empty_directory() {
    use std::os::unix::fs::PermissionsExt;
    let target = tempfile::TempDir::new().unwrap();
    for mode in [0o700, 0o600] {
        let permissions = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(target.path(), permissions).unwrap();
        assert_symlink_of_a_stub_stays(target.path()).await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn test_clone_stub_in_a_closed_directory() {
    use std::os::unix::fs::PermissionsExt;
    let target = tempfile::TempDir::new().unwrap();
    std::fs::write(target.path().join("other.zip"), b"other").unwrap();
    for mode in [0o000, 0o600] {
        let permissions = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(target.path(), permissions).unwrap();
        assert_symlink_of_a_stub_stays(target.path()).await;
    }
    let permissions = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(target.path(), permissions).unwrap();
}
