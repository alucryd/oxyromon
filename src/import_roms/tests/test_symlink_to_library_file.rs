use super::*;
use crate::test_support::TestEnv;

const DAT: &str = "Test System (20200721).dat";
const ROM: &str = "Test Game (USA, Europe).rom";

/// An imported ROM, and a folder outside the library holding a symlink of the
/// same name to its file: the environment, the folder and the symlink.
async fn setup() -> (TestEnv, PathBuf, PathBuf) {
    let mut env = TestEnv::with_dat(DAT).await;
    let rom = env.fixture(ROM).await;
    env.import_roms(&[&rom]).await;
    let romfile = env.single_romfile().await;
    let folder = env.sibling_directory("links");
    let link = folder.join(ROM);
    std::os::unix::fs::symlink(env.romfile_path(&romfile), &link).unwrap();
    (env, folder, link)
}

/// Adds a system that lists the same ROM.
async fn import_system(env: &mut TestEnv, name: &str) {
    let system = env.system().await;
    env.import_dat_replacing(
        DAT,
        &[(
            &format!("<name>{}</name>", system.name),
            &format!("<name>{name}</name>"),
        )],
    )
    .await;
}

#[tokio::test]
async fn listed_by_a_system_of_the_same_folder() {
    // given two systems sharing a folder, where the symlink would replace the
    // file it leads to
    let (mut env, folder, link) = setup().await;
    let name = format!("{} (Extra)", env.system().await.name);
    import_system(&mut env, &name).await;

    // when the symlink is imported, then both stay
    env.assert_import_keeps_library(&[], &folder).await;
    assert!(link.is_symlink());
}

#[tokio::test]
async fn listed_by_another_system() {
    // given
    let (mut env, folder, link) = setup().await;
    import_system(&mut env, "Other System").await;

    // when the symlink is imported, then both stay
    env.assert_import_keeps_library(&["-s", "Other System"], &folder)
        .await;
    assert!(link.is_symlink());
}

#[tokio::test]
async fn duplicate() {
    // given
    let (mut env, folder, link) = setup().await;

    // when the symlink is imported, then both stay
    for flags in [&["-t"][..], &["-d"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &folder).await;
        assert!(link.is_symlink(), "{flags:?}");
    }
}

/// Imports `folder` for `system`, whose symlink leads to the file at `path`, where the
/// ROM matched belongs. The file must stay, and become the ROM's.
async fn check_target_becomes_the_roms(
    env: &mut TestEnv,
    system: &str,
    folder: &Path,
    path: &Path,
) {
    let content = std::fs::read(env.fixture_source(ROM)).unwrap();

    env.run(&["import-roms", "-s", system, folder.to_str().unwrap()])
        .await
        .unwrap();

    assert!(!path.is_symlink());
    assert_eq!(std::fs::read(path).unwrap(), content);
    for system in find_systems(&mut env.connection).await {
        for romfile in env.romfiles_of(&system).await {
            assert_eq!(env.romfile_path(&romfile), path);
        }
        assert_eq!(env.roms_with_romfiles(&system).await.len(), 1);
    }
}

#[tokio::test]
async fn listed_by_other_hashes_in_the_same_folder() {
    // given two systems sharing a folder, without a hash in common
    let mut env = TestEnv::new().await;
    let [crc, md5, sha1] = [
        ("crc=\"", "no_crc=\""),
        ("md5=\"", "no_md5=\""),
        ("sha1=\"", "no_sha1=\""),
    ];
    env.import_dat_replacing(DAT, &[md5, sha1]).await;
    let rom = env.fixture(ROM).await;
    env.import_roms(&[&rom]).await;
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);
    let system = env.system().await;
    env.import_dat_replacing(
        DAT,
        &[
            crc,
            md5,
            (
                &format!("<name>{}</name>", system.name),
                &format!("<name>{} (Extra)</name>", system.name),
            ),
        ],
    )
    .await;
    let folder = env.sibling_directory("links");
    std::os::unix::fs::symlink(&path, folder.join(ROM)).unwrap();

    // when, then
    let name = format!("{} (Extra)", system.name);
    check_target_becomes_the_roms(&mut env, &name, &folder, &path).await;
}

#[tokio::test]
async fn file_in_place_not_imported_yet() {
    // given a file where its ROM belongs, which no row leads to
    let mut env = TestEnv::with_dat(DAT).await;
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(ROM);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::copy(env.fixture_source(ROM), &path).unwrap();
    let folder = env.sibling_directory("links");
    std::os::unix::fs::symlink(&path, folder.join(ROM)).unwrap();

    // when, then
    check_target_becomes_the_roms(&mut env, &system.name, &folder, &path).await;
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn name_not_utf8() {
    use std::os::unix::ffi::OsStrExt;

    // given a library file, and a symlink to it whose name is not valid UTF-8
    let (mut env, folder, link) = setup().await;
    let bad_link = folder.join(std::ffi::OsStr::from_bytes(b"\xff\xfe.rom"));
    std::fs::rename(&link, &bad_link).unwrap();
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);

    // when the symlink is imported with the file cut short, then with it empty,
    // then both stay
    for size in [100, 0] {
        env.truncate(&path, size).await;
        for flags in [&[][..], &["-t"], &["-d"], &["-f", "-d"]] {
            env.assert_import_keeps_library(flags, &folder).await;
            assert!(bad_link.is_symlink(), "{size} {flags:?}");
        }
    }
}
