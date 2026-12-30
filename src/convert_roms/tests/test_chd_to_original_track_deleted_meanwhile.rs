use super::*;

/// A track extracted from the CHD is deleted once checked, and another file may come to its
/// place: nothing is stored, as the CHD is the game's only file, and the run goes on.
#[tokio::test]
async fn test() {
    for is_replaced in [false, true] {
        // given
        let mut env = TestEnv::with_dat(DAT).await;
        for fixture in [
            "Test Game (USA, Europe) (Multiple Tracks).chd",
            "Test Game (USA, Europe) (Multiple Tracks).cue",
        ] {
            let path = env.fixture(fixture).await;
            env.import_roms(&[&path]).await;
        }
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let rows = env.rows().await;
        let place = system_directory.join("Test Game (USA, Europe) (CUE BIN) (Track 01).bin");
        let mut expected = contents(&system_directory);
        if is_replaced {
            expected.insert(place.clone(), b"other".to_vec());
        }
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let directory = system_directory.clone();
        let next_term = term.clone();
        // the first track is checked by the time the second one is
        term.on_text("Checking", move || {
            next_term.on_text("Checking", move || {
                let mut paths = contents(&directory).into_keys();
                let track = paths.find(|path| path.file_name() == place.file_name());
                std::fs::remove_file(track.unwrap()).unwrap();
                if is_replaced {
                    std::fs::write(&place, b"other").unwrap();
                }
            });
        });

        // when
        let result = env.run(&["convert-roms", "-f", "ORIGINAL", "-a"]).await;

        // then
        assert!(result.is_ok(), "{is_replaced}: {result:?}");
        let output = term.contents();
        assert!(
            output.contains("(Track 01).bin\" is no longer there, skipping"),
            "{is_replaced}: {output}"
        );
        assert!(contents(&system_directory) == expected, "{is_replaced}");
        assert_eq!(env.rows().await, rows, "{is_replaced}");
    }
}
