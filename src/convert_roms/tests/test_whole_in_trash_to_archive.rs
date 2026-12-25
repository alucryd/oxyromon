use super::*;
use std::collections::HashSet;

#[tokio::test]
async fn test() {
    for (format, extension) in [("ZIP", "zip"), ("7Z", "7z")] {
        // given a game sort-roms ignores
        let (mut env, system_directory) = loose_games(&[(
            "Game (Japan)",
            &[
                ("Game (Japan).bin", b"the track"),
                ("Game (Japan).cue", b"the cue sheet"),
            ],
        )])
        .await;
        env.run(&["sort-roms", "-y", "-a", "-r", "US"])
            .await
            .unwrap();
        let trash = system_directory.join("Trash");
        assert_eq!(dir_entry_names(&trash).len(), 2);

        // when
        env.run(&["convert-roms", "-a", "-f", format])
            .await
            .unwrap();

        // then
        assert_eq!(
            dir_entry_names(&trash),
            HashSet::from([format!("Game (Japan).{extension}")])
        );
    }
}
