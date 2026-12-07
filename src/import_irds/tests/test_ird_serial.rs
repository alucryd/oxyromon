use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given games sharing a title, told apart by their serials and versions
    let mut env = TestEnv::with_dat("Test System (20261204) (Serials).dat").await;
    let games = find_games(&mut env.connection).await;
    let (mut ird, _) = parse_ird(&env.fixture_source("Test Game (USA).ird"))
        .await
        .unwrap();
    ird.game_name = String::from("Test Game");
    let mut pick = |game_id: &str, version: &str, firmware: &str| {
        ird.game_id = game_id.to_string();
        ird.update_version = firmware.to_string();
        ird.game_version = version.to_string();
        // two releases may share an APP_VER, which Redump does not give
        ird.app_version = String::from("01.00");
        unattended_game(&games, &ird).map(|game| game.name.clone())
    };

    // then a game's second serial finds it, whatever its version
    assert_eq!(
        pick("BLJM60012", "09.99", "1.00").unwrap(),
        "Test Game (Japan, Asia)"
    );
    // a serial games share is told apart by its version, written either way,
    // then by the firmware update the disc carries
    assert_eq!(
        pick("BLUS30027", "01.01", "3.42").unwrap(),
        "Test Game (USA)"
    );
    assert_eq!(
        pick("BLUS30027", "01.02", "3.50").unwrap(),
        "Test Game (USA) (Rev 1) (FW3.50)"
    );
    assert_eq!(
        pick("BLUS30027", "01.02", "3.42").unwrap(),
        "Test Game (USA) (Rev 1) (FW3.42)"
    );
    assert!(
        pick("BLUS30027", "01.02", "9.99")
            .unwrap_err()
            .to_string()
            .starts_with("Several games have serial BLUS30027")
    );
    // and a serial no game has falls back to the title, which all share here
    assert!(
        pick("BLES00000", "01.00", "1.00")
            .unwrap_err()
            .to_string()
            .starts_with("Several games are named")
    );
}
