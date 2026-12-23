use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a system whose folder is a symlink to a directory that holds, at
    // its disk's place, a symlink to a CHD kept elsewhere
    let mut env = TestEnv::new().await;
    let system = import_mame_cd_dat(&mut env).await;
    let library = env.tmp_directory.join("library");
    let link_path = library.join("sfiii3").join("cap-33s-2.v1.chd");
    std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
    let chd_path = env.fixture(MAME_CD_CHD).await;
    std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();
    let system_directory = env.system_directory(&system).await;
    std::os::unix::fs::symlink(&library, &system_directory).unwrap();

    // when
    env.import_roms(&[&system_directory]).await;

    // then the symlink stays where it is, linked to the disk, and so does the
    // file it leads to
    assert_mame_cd_chd_imported_in_place(&mut env, &system).await;
    assert_eq!(std::fs::read_link(&link_path).unwrap(), chd_path);
    assert!(!chd_path.is_symlink());
    assert_eq!(
        std::fs::read(&chd_path).unwrap(),
        std::fs::read(env.fixture_source(MAME_CD_CHD)).unwrap()
    );
}
