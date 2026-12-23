use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given the disk's CHD in its game's folder, its name in another case
    let mut env = TestEnv::new().await;
    let system = import_mame_cd_dat(&mut env).await;
    let game_directory = env.system_directory(&system).await.join("sfiii3");
    let chd_path = game_directory.join("CAP-33S-2.V1.chd");
    std::fs::create_dir_all(&game_directory).unwrap();
    std::fs::copy(env.fixture_source(MAME_CD_CHD), &chd_path).unwrap();

    // when
    env.import_roms(&[&chd_path]).await;

    // then it takes the disk's name
    assert_mame_cd_chd_imported_in_place(&mut env, &system).await;
}
