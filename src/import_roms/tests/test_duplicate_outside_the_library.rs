use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    for fixture in [
        "Test Game (USA, Europe).rom",
        "Test Game (USA, Europe).rom.zip",
        "Test Game (USA, Europe).cso",
    ] {
        // given an imported ROM
        let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
        let path = env.fixture(fixture).await;
        env.import_roms(&[&path]).await;
        let romfile = env.single_romfile().await;

        for flag in ["-t", "-d"] {
            // when a copy of it, under the same name, is imported from outside
            let duplicate = env.fixture(fixture).await;
            env.run(&["import-roms", "-f", flag, duplicate.to_str().unwrap()])
                .await
                .unwrap();

            // then the copy is gone, and the library's file is not
            assert!(!duplicate.exists(), "{fixture} {flag}");
            assert!(env.romfile_path(&romfile).is_file(), "{fixture} {flag}");
        }

        // and only the first copy was trashed
        let trash = env.rom_directory.join("Trash").join("Duplicate");
        let trashed = std::fs::read_dir(&trash).unwrap().count();
        assert_eq!(trashed, 1, "{fixture}");
    }
}
