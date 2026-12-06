use super::*;
use crate::database::find_games;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, ADD_ON_CONTENT, APPLICATION, PATCH, nsp};

const BASE: u64 = 0x0100_0000_0001_0000;
const NAMES: &[(Language, &str)] = &[
    (Language::BritishEnglish, "Test Game: Colour"),
    (Language::Japanese, "テストゲーム"),
];

#[tokio::test]
async fn test() {
    // given a base game, its update and a DLC, named as their owner pleased
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    for (file_name, title) in [
        (
            "game.nsp",
            switch::Title {
                title_id: BASE,
                application_id: BASE,
                version: 0,
                title_type: APPLICATION,
                nacp: Some((NAMES, "1.0.0")),
            },
        ),
        (
            "update.nsp",
            switch::Title {
                title_id: BASE | 0x800,
                application_id: BASE,
                version: 0x20000,
                title_type: PATCH,
                nacp: Some((NAMES, "1.0.2")),
            },
        ),
        (
            "dlc.nsp",
            switch::Title {
                title_id: BASE + 0x1001,
                application_id: BASE,
                version: 0x10000,
                title_type: ADD_ON_CONTENT,
                nacp: None,
            },
        ),
    ] {
        std::fs::write(system_directory.join(file_name), nsp(&title)).unwrap();
    }
    // and a second copy of the base game
    std::fs::copy(
        system_directory.join("game.nsp"),
        system_directory.join("game copy.nsp"),
    )
    .unwrap();
    let dat_directory = env.tmp_directory.join("DAT");

    // when
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &system_directory,
        Some(&dat_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
        || Ok(switch::keys()),
    )
    .await
    .unwrap();

    // then each is named after its title, the update and DLC clones of the
    // base game
    let dat_path = dat_directory.join("Test System (42).dat");
    let dat = std::fs::read_to_string(&dat_path).unwrap();
    for expected in [
        r#"<game name="Test Game - Colour [0100000000010000]">"#,
        r#"<game name="Test Game - Colour [0100000000010800] (Update) (v1.0.2)" cloneof="Test Game - Colour [0100000000010000]">"#,
        r#"<game name="Test Game - Colour [0100000000011001] (DLC)" cloneof="Test Game - Colour [0100000000010000]">"#,
        "<serial>0100000000010800</serial>",
        "<version>131072</version>",
        r#"<rom name="update.nsp""#,
        // the copy, listed first, gets the title's name, the other its file's
        r#"<game name="game">"#,
    ] {
        assert!(dat.contains(expected), "{expected} not in {dat}");
    }

    // and the DAT imports, the update and DLC the base game's clones
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let games = find_games(&mut env.connection).await;
    let base = games
        .iter()
        .find(|game| game.name == "Test Game - Colour [0100000000010000]")
        .unwrap();
    assert_eq!(games.len(), 4);
    for game in games
        .iter()
        .filter(|game| game.id != base.id && game.name != "game")
    {
        assert_eq!(game.parent_id, Some(base.id), "{}", game.name);
    }
    let update = games
        .iter()
        .find(|game| game.name.contains("(Update)"))
        .unwrap();
    assert_eq!(update.version.as_deref(), Some("131072"));
    assert_eq!(update.serials.0, ["0100000000010800"]);
}
