use super::*;
use crate::test_support::TestEnv;

/// Extracts two GDI games in CHDs, a stray file named `name` in the first one's
/// folder, and checks that the first is skipped and the second extracted.
async fn assert_not_extracted_over(name: &str) {
    // given
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let stray = system_directory.join(BAD_GDI_GAME).join(name);
    std::fs::write(&stray, b"stray").unwrap();

    // when, then
    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", "ORIGINAL", "-a"],
        &format!("{name}\" already exists"),
    )
    .await;
    assert_eq!(std::fs::read(&stray).unwrap(), b"stray");
    assert!(
        system_directory
            .join(GOOD_GDI_GAME)
            .join("track03.bin")
            .is_file()
    );
}

#[tokio::test]
async fn test_track() {
    assert_not_extracted_over("track03.bin").await;
}

/// The CHD is extracted under names of its own, which the tracks then lose.
#[tokio::test]
async fn test_extraction_names() {
    for name in ["1.bin", "2.raw"] {
        assert_not_extracted_over(&format!("{BAD_GDI_GAME}.{name}")).await;
    }
    assert_not_extracted_over(&format!(".{BAD_GDI_GAME}.gdi")).await;
}
