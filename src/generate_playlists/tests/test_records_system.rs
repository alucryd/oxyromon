use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20230105) (Multiple Discs).dat").await;
    let system = env.system().await;
    for i in 1..=2 {
        let romfile_name = format!("Test Game (USA, Europe) (Disc {}).iso", i);
        let romfile_path = env.fixture(&romfile_name).await;
        env.import_roms(&[&romfile_path]).await;
    }

    // when
    process_system(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();

    // then
    let romfiles = env.romfiles().await;
    let playlist = romfiles
        .iter()
        .find(|romfile| romfile.romfile_type == RomfileType::Playlist as i64)
        .unwrap();
    assert_eq!(playlist.system_id, Some(system.id));
}
