use super::*;

#[tokio::test]
async fn test() {
    // given two discs and their playlist, and another file at the playlist's place
    let mut env = TestEnv::with_dat("Test System (20230105) (Multiple Discs).dat").await;
    for disc in 1..=2 {
        let path = env
            .fixture(&format!("Test Game (USA, Europe) (Disc {disc}).iso"))
            .await;
        env.import_roms(&[&path]).await;
    }
    env.run(&["generate-playlists", "-a"]).await.unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let playlist = std::fs::read(system_directory.join("Test Game (USA, Europe).m3u")).unwrap();
    let directory = system_directory.join("1G1R");
    let place = directory.join("Test Game (USA, Europe).m3u");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(&place, b"another file").unwrap();
    let sort = ["sort-roms", "-a", "-y", "-o", "US"];

    // when
    env.run(&sort).await.unwrap();

    // then the discs move, and the playlist stays
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    assert_eq!(
        std::fs::read(system_directory.join("Test Game (USA, Europe).m3u")).unwrap(),
        playlist
    );
    assert_eq!(dir_entry_names(&directory).len(), 3);

    // and when its place is free, then it follows
    std::fs::remove_file(&place).unwrap();
    env.run(&sort).await.unwrap();
    assert_eq!(std::fs::read(&place).unwrap(), playlist);
    for romfile in env.romfiles().await {
        assert!(romfile.path.starts_with("Test System/1G1R/"));
        assert!(env.romfile_path(&romfile).is_file());
    }
}
