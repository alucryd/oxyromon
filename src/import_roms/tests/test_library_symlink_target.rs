use super::*;
use crate::test_support::TestEnv;

const ROM: &str = "Test Game (USA, Europe).rom";

/// A ROM imported as a symlink to `target`.
async fn import_symlink_to(env: &mut TestEnv, target: &Path) -> PathBuf {
    let link = env.tmp_directory.join(ROM);
    std::os::unix::fs::symlink(target, &link).unwrap();
    env.import_roms(&[&env.tmp_directory.clone()]).await;
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);
    assert!(path.is_symlink());
    path
}

#[tokio::test]
async fn file() {
    // given a ROM imported as a symlink to a file of another name elsewhere
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let elsewhere = env.sibling_directory("elsewhere");
    let target = elsewhere.join("original.bin");
    std::fs::copy(env.fixture_source(ROM), &target).unwrap();
    import_symlink_to(&mut env, &target).await;

    // when the file it leads to is imported, then it stays
    for flags in [&["-t"][..], &["-d"]] {
        env.assert_import_keeps_library(flags, &elsewhere).await;
        assert!(target.is_file(), "{flags:?}");
    }
}

#[tokio::test]
async fn another_symlink() {
    // given a ROM imported as a symlink to another symlink
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let original = env.sibling_directory("elsewhere").join("original.bin");
    std::fs::copy(env.fixture_source(ROM), &original).unwrap();
    let links = env.sibling_directory("links");
    let target = links.join("link.rom");
    std::os::unix::fs::symlink(&original, &target).unwrap();
    import_symlink_to(&mut env, &target).await;

    // when the symlink it leads to is imported, then it stays
    for flags in [&["-t"][..], &["-d"]] {
        env.assert_import_keeps_library(flags, &links).await;
        assert!(target.is_symlink(), "{flags:?}");
    }
}

#[tokio::test]
async fn name_in_another_case() {
    // given a ROM imported as a symlink, renamed since to another case
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let target = env.sibling_directory("elsewhere").join("original.bin");
    std::fs::copy(env.fixture_source(ROM), &target).unwrap();
    let path = import_symlink_to(&mut env, &target).await;
    std::fs::rename(&path, path.with_file_name(ROM.to_uppercase())).unwrap();
    if !path.exists() {
        // the disk is case-sensitive
        return;
    }

    // when the library is imported, then it stays
    let library = env.rom_directory.clone();
    for flags in [&["-t"][..], &["-d"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
