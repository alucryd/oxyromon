use super::*;

#[tokio::test]
async fn test() {
    // given a GDI game with a track in a CHD of its own, and a disc after it
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;

    for (format, expected) in [
        ("ORIGINAL", "z disc.iso"),
        ("ZIP", "Test Game (USA).zip"),
        ("7Z", "Test Game (USA).7z"),
    ] {
        // when
        let (destination, output) = export_system(&mut env, format).await;

        // then the GDI game alone is skipped
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([expected.to_owned()]),
            "{format}"
        );
        assert!(
            output.contains("ROMs beside the CHD, skipping"),
            "{format}: {output}"
        );
    }
}
