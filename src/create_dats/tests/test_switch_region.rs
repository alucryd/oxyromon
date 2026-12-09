use super::*;
use crate::database::find_games;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, APPLICATION, PATCH, nsp};

#[tokio::test]
async fn test() {
    // given a game whose file name carries its regions
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let title = switch::Title {
        title_id: 0x0100_0000_0001_0000,
        application_id: 0x0100_0000_0001_0000,
        version: 0,
        title_type: APPLICATION,
        nacp: Some((&[(Language::AmericanEnglish, "Test Game")], "1.0.0")),
        languages: &[],
        rated: &[],
    };
    std::fs::write(system_directory.join("game (USA, Europe).nsp"), nsp(&title)).unwrap();
    // and its update, named after another region
    let update = switch::Title {
        title_id: 0x0100_0000_0001_0800,
        title_type: PATCH,
        version: 0x10000,
        ..title
    };
    std::fs::write(system_directory.join("update (Japan).nsp"), nsp(&update)).unwrap();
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

    // then its title's name keeps them, and sorting can read them
    let dat_path = dat_directory.join("Test System (42).dat");
    let dat = std::fs::read_to_string(&dat_path).unwrap();
    let expected = r#"<game name="Test Game [0100000000010000] (USA, Europe)">"#;
    assert!(dat.contains(expected), "{expected} not in {dat}");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let games = find_games(&mut env.connection).await;
    let base = games
        .iter()
        .find(|game| game.name == "Test Game [0100000000010000] (USA, Europe)")
        .unwrap();
    assert_eq!(base.regions, "US-EU");
    // the update, in its own DAT, keeps its own region
    let dat_path = dat_directory.join("Test System (Updates) (42).dat");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let games = find_games(&mut env.connection).await;
    let update = games.iter().find(|game| game.id != base.id).unwrap();
    assert!(
        update
            .name
            .starts_with("Test Game [0100000000010800] (Japan) (Update)")
    );
    assert_eq!(update.regions, "JP");
}
