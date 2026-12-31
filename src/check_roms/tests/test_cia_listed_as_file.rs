use super::checked;
use crate::test_support::TestEnv;

/// A CIA that its DAT lists as one ROM, whatever the ROM's name, is checked by
/// its own hash.
#[tokio::test]
async fn test() {
    for rom_name in ["Title.cia", "Title"] {
        for is_damaged in [false, true] {
            // given
            let mut env = TestEnv::new().await;
            let cia_path = env.fixture("Test Game (USA, Europe).cia").await;
            let mut bytes = std::fs::read(&cia_path).unwrap();
            env.import_games_dat("Test System", "1", &[("Title", &[(rom_name, &bytes)])])
                .await;
            env.run(&["import-roms", "--as-is", cia_path.to_str().unwrap()])
                .await
                .unwrap();
            let romfile = env.single_romfile().await;
            assert!(romfile.path.ends_with("/Title.cia"));
            if is_damaged {
                // the footer, which no ROM of a title's DAT covers
                *bytes.last_mut().unwrap() ^= 1;
                std::fs::write(env.romfile_path(&romfile), bytes).unwrap();
            }

            // when
            let report = checked(&mut env, &[]).await;

            // then
            assert_eq!(report.passed, usize::from(!is_damaged), "{rom_name}");
            let romfile = env.single_romfile().await;
            assert_eq!(romfile.path.contains("/Trash/"), is_damaged, "{rom_name}");
        }
    }
}
