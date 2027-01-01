use super::*;
use crate::test_support::TestEnv;

/// A set with one track in a CHD and the others loose is skipped, and not the disc
/// after it.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    for (format, name) in [
        ("7Z", "Test Game (USA).7z"),
        ("CHD", "z disc.chd"),
        ("ORIGINAL", "z disc.iso"),
        ("ZIP", "Test Game (USA).zip"),
    ] {
        let (exported, output) = export_system(&mut env, format).await;
        assert!(
            output.contains("\"track02.raw\" is not in \"Test System/"),
            "{output}"
        );
        assert_eq!(exported, HashSet::from([name.to_owned()]));
    }
}

#[tokio::test]
async fn test_to_gdi() {
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    // `GDI` is for the systems of this name alone
    sqlx::query("UPDATE systems SET name = 'Sega - Dreamcast'")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let (exported, output) = export_system(&mut env, "GDI").await;
    assert!(
        output.contains("\"track02.raw\" is not in \"Test System/"),
        "{output}"
    );
    assert_eq!(exported, HashSet::new());
}
