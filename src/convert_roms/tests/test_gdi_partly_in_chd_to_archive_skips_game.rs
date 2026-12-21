use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

const GAME: &str = "Dreamcast Game (USA)";

#[tokio::test]
async fn test() {
    // given a GDI game with a track in a CHD of its own, and a disc after it
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    let system = env.system().await;
    let before = game_state(&mut env, &system, GAME).await;

    for format in ["ZIP", "7Z"] {
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();

        // then the GDI game alone is skipped
        assert_eq!(
            game_state(&mut env, &system, GAME).await,
            before,
            "{format}"
        );
        let output = term.contents();
        assert!(
            output.contains("ROMs beside the CHD, skipping"),
            "{format}: {output}"
        );
        let disc = format!("Test Game (USA).{}", format.to_lowercase());
        assert!(
            env.romfiles()
                .await
                .iter()
                .any(|romfile| romfile.path.ends_with(&disc)),
            "{format}"
        );
    }
}
