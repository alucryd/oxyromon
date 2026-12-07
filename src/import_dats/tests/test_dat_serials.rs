use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let dat = env.fixture_source("Test System (20261204) (Serials).dat");

    // when
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();

    // then each serial is kept once, without its spaces, dashes, case and
    // what follows a `/`, with the game's version
    let games: Vec<(String, Vec<String>, Option<String>)> = find_games(&mut env.connection)
        .await
        .into_iter()
        .map(|game| (game.name, game.serials.0, game.version))
        .collect();
    let owned = |serials: &[&str]| serials.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        games,
        vec![
            (String::from("Test Game (Europe)"), vec![], None),
            // not a Sony serial: cut at `/` or `#`, without separators
            (
                String::from("Test Game (Japan) (Sega)"),
                owned(&["T8101N", "MK81088"]),
                None
            ),
            (
                String::from("Test Game (Japan) (The Best)"),
                owned(&["BLJM60062"]),
                Some(String::from("01.00"))
            ),
            (
                String::from("Test Game (Japan, Asia)"),
                owned(&["BCAS20005", "BLJM60012"]),
                Some(String::from("01.05"))
            ),
            (
                String::from("Test Game (USA)"),
                owned(&["BLUS30027"]),
                Some(String::from("01.01"))
            ),
            (
                String::from("Test Game (USA) (Rev 1) (FW3.42)"),
                owned(&["BLUS30027"]),
                Some(String::from("1.02"))
            ),
            (
                String::from("Test Game (USA) (Rev 1) (FW3.50)"),
                owned(&["BLUS30027"]),
                Some(String::from("01.02"))
            ),
        ]
    );
}
