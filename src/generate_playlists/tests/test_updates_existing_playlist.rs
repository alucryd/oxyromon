use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20230105) (Multiple Discs).dat").await;
    let system = env.system().await;
    for i in 1..=2 {
        let romfile_name = format!("Test Game (USA, Europe) (Disc {}).iso", i);
        let romfile_path = env.fixture(&romfile_name).await;
        env.import_roms(&[&romfile_path]).await;
    }

    process_system(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    let first_playlist = env
        .romfiles()
        .await
        .into_iter()
        .find(|rf| rf.romfile_type == RomfileType::Playlist as i64)
        .unwrap();

    // Regenerating updates the existing system-scoped playlist row in place
    // rather than inserting a duplicate.
    process_system(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    let playlists: Vec<Romfile> = env
        .romfiles()
        .await
        .into_iter()
        .filter(|rf| rf.romfile_type == RomfileType::Playlist as i64)
        .collect();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].id, first_playlist.id);
    assert_eq!(playlists[0].system_id, Some(system.id));
    assert_eq!(playlists[0].path, first_playlist.path);
}
