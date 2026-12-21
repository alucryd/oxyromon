use super::*;
use crate::test_support::TestEnv;

/// A game sort-roms ignored is whole in the trash, and converts there as any
/// other does.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    env.run(&["sort-roms", "-y", "-a", "-r", "EU"])
        .await
        .unwrap();
    let trash = system_directory.join("Trash");
    let loose = ["disc.gdi", "track01.bin", "track02.raw", "track03.bin"];

    for (format, expected) in [
        ("CHD", vec![".chd", "/disc.gdi", "/IP.BIN"]),
        (
            "ORIGINAL",
            vec![
                "/disc.gdi",
                "/track01.bin",
                "/track02.raw",
                "/track03.bin",
                "/IP.BIN",
            ],
        ),
        ("CHD", vec![".chd", "/disc.gdi", "/IP.BIN"]),
        ("ZIP", vec![".zip"]),
    ] {
        // when
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();

        // then
        for game in [BAD_GDI_GAME, GOOD_GDI_GAME] {
            for suffix in &expected {
                assert!(
                    trash.join(format!("{game}{suffix}")).is_file(),
                    "{format}: {game}{suffix}"
                );
            }
        }
        assert_eq!(env.romfiles().await.len(), 2 * expected.len(), "{format}");
        assert!(loose.iter().all(|name| !trash.join(name).exists()));
    }
}
