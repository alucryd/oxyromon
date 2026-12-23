use super::*;
use crate::test_support::{GDI_GAME, RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI game with a track in a CHD of its own, and a disc after it
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    let system = env.system().await;
    let before = game_state(&mut env, &system, GDI_GAME).await;
    let paths: Vec<&str> = before
        .1
        .iter()
        .filter_map(|(_, path)| path.as_deref())
        .collect();
    assert_eq!(paths.len(), 4);
    assert_eq!(
        paths.iter().filter(|path| path.ends_with(".chd")).count(),
        1
    );
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then the GDI game alone is skipped
    let output = term.contents();
    assert!(
        output.contains("GDI sets are not converted to CHD, skipping"),
        "{output}"
    );
    assert_eq!(game_state(&mut env, &system, GDI_GAME).await, before);
    assert!(
        env.romfiles()
            .await
            .iter()
            .any(|romfile| romfile.path.ends_with("z disc.chd"))
    );
}
