use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a system whose folder is a symlink to a directory that already
    // holds its disk's CHD at its place
    let mut env = TestEnv::new().await;
    let system = import_mame_cd_dat(&mut env).await;
    let library = env.tmp_directory.join("library");
    let chd_path = library.join("sfiii3").join("cap-33s-2.v1.chd");
    std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
    std::fs::copy(env.fixture_source(MAME_CD_CHD), &chd_path).unwrap();
    let system_directory = env.system_directory(&system).await;
    std::os::unix::fs::symlink(&library, &system_directory).unwrap();

    // when
    env.import_roms(&[&system_directory]).await;

    // then the file stays where it is, linked to the disk
    assert_mame_cd_chd_imported_in_place(&mut env, &system).await;
    assert_eq!(
        std::fs::read(&chd_path).unwrap(),
        std::fs::read(env.fixture_source(MAME_CD_CHD)).unwrap()
    );
}
