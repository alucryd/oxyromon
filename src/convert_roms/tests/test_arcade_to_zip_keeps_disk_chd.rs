use super::*;
use crate::test_support::dir_entry_names;
use std::collections::HashSet;

#[tokio::test]
async fn test() {
    // given
    let (mut env, staged) = TestEnv::with_staged_arcade_games(true).await;
    let chd = std::fs::read(staged.join("hdd.chd")).unwrap();
    env.import_roms(&[&staged]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let folder = system_directory.join("game");

    // when, from the loose files as imported, then as extracted
    for format in ["ZIP", "ORIGINAL", "ZIP"] {
        env.run(&["convert-roms", "-a", "-f", format])
            .await
            .unwrap();

        // then
        assert!(std::fs::read(folder.join("hdd.chd")).is_ok_and(|data| data == chd));
        for romfile in env.romfiles().await {
            assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
        }
    }
    assert_eq!(
        dir_entry_names(&folder),
        HashSet::from(["hdd.chd".to_string()])
    );
    assert!(system_directory.join("game.zip").is_file());
}
