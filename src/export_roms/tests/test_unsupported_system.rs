use super::*;
use crate::test_support::TestEnv;

/// Systems a format can't hold are left alone, with a warning saying why.
#[tokio::test]
async fn test_unsupported_system_is_skipped() {
    for (format, warning) in [
        ("GDI", "GDI format is only supported for Dreamcast systems"),
        (
            "CHD",
            "Only [\"ORIGINAL\", \"ZIP\"] are supported for arcade systems",
        ),
    ] {
        // given
        let mut env = TestEnv::with_dat("Test System (20241230) (MAME Mixed).dat").await;
        let rom_path = env.fixture("Test Game (USA, Europe).rom").await;
        env.import_roms(&[&rom_path]).await;

        // when
        let (exported, output) = export_system(&mut env, format).await;

        // then
        assert!(output.contains(warning), "{format}: {output}");
        assert_eq!(exported, HashSet::new(), "{format}");
    }
}
