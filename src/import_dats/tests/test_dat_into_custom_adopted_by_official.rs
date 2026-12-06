// An official update listing a custom game under its own name makes it official.

use super::*;
use crate::config::set_string;
use crate::test_support::TestEnv;

const DAT: &str = r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Test System</name>
		<description>Test System</description>
		<version>20220101</version>
	</header>
	<game name="Another Test Game (USA, Europe)">
		<description>Another Test Game (USA, Europe)</description>
		<rom name="Another Test Game (USA, Europe).rom" size="256" crc="6ce4d2d6"
			md5="051590b60b856b9ea5df1715f7a6b969" sha1="79042aad92ac640f218f2e157fcb461714f8d6e7" />
	</game>
</datafile>
"#;

#[tokio::test]
async fn test() {
    // given a custom game with its file
    let mut env = TestEnv::new().await;
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;
    env.import_dats(&["Test System (20200721).dat"]).await;
    let supplement_path = env.fixture_source("Test System Supplement (20200801).dat");
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        supplement_path.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let romfile_path = env.fixture("Another Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    let dat_path = env.tmp_directory.join("Test System (20220101).dat");
    std::fs::write(&dat_path, DAT).unwrap();

    // when
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the game is official, its file kept
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), 1);
    assert!(!games[0].custom);
    let roms = find_roms(&mut env.connection).await;
    let romfile_id = roms[0].romfile_id.unwrap();
    let romfiles = find_romfiles(&mut env.connection).await;
    let romfile = romfiles
        .iter()
        .find(|romfile| romfile.id == romfile_id)
        .unwrap();
    assert!(env.romfile_path(romfile).is_file());
}
