use super::*;
use crate::database::find_games;
use crate::test_support::TestEnv;
use shiratsu_naming::naming::nointro::{NoIntroName, NoIntroToken};
use test_support::switch::{self, ADD_ON_CONTENT, APPLICATION, Board, Language, PATCH, nsp};

/// The language codes a No-Intro name parser reads from `name`.
fn languages(name: &str) -> Vec<String> {
    NoIntroName::try_parse(name)
        .unwrap()
        .iter()
        .filter_map(|token| match token {
            NoIntroToken::Languages(languages) => Some(languages),
            _ => None,
        })
        .flatten()
        .map(|language| language.code.to_string())
        .collect()
}

#[tokio::test]
async fn test() {
    // given games whose file names carry no region, rated by different boards
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let names: &[(Language, &str)] = &[(Language::AmericanEnglish, "Test Game")];
    let world = switch::Title {
        title_id: 0x0100_0000_0001_0000,
        application_id: 0x0100_0000_0001_0000,
        version: 0,
        title_type: APPLICATION,
        nacp: Some((names, "1.0.0")),
        languages: &[
            Language::AmericanEnglish,
            Language::BritishEnglish,
            Language::Japanese,
            Language::CanadianFrench,
        ],
        rated: &[Board::Cero, Board::Esrb, Board::Pegi, Board::Acb],
    };
    std::fs::write(system_directory.join("world.nsp"), nsp(&world)).unwrap();
    let west = switch::Title {
        title_id: 0x0100_0000_0002_0000,
        application_id: 0x0100_0000_0002_0000,
        languages: &[Language::AmericanEnglish],
        rated: &[Board::Esrb, Board::Usk, Board::ClassInd],
        ..world
    };
    std::fs::write(system_directory.join("west.nsp"), nsp(&west)).unwrap();
    let australia = switch::Title {
        title_id: 0x0100_0000_0003_0000,
        application_id: 0x0100_0000_0003_0000,
        languages: &[],
        rated: &[Board::Acb],
        ..world
    };
    std::fs::write(system_directory.join("australia.nsp"), nsp(&australia)).unwrap();
    let asia = switch::Title {
        title_id: 0x0100_0000_0005_0000,
        application_id: 0x0100_0000_0005_0000,
        languages: &[
            Language::German,
            Language::Spanish,
            Language::Italian,
            Language::Dutch,
            Language::Portuguese,
            Language::Russian,
            Language::Korean,
            Language::TraditionalChinese,
        ],
        rated: &[Board::GracGcrb, Board::Gsrmr],
        ..world
    };
    std::fs::write(system_directory.join("asia.nsp"), nsp(&asia)).unwrap();
    let fallback = switch::Title {
        title_id: 0x0100_0000_0006_0000,
        application_id: 0x0100_0000_0006_0000,
        languages: &[],
        rated: &[Board::ClassInd, Board::Russian],
        ..world
    };
    std::fs::write(system_directory.join("fallback.nsp"), nsp(&fallback)).unwrap();
    // one whose file name says otherwise
    let named = switch::Title {
        title_id: 0x0100_0000_0004_0000,
        application_id: 0x0100_0000_0004_0000,
        ..west
    };
    std::fs::write(system_directory.join("named (Japan).nsp"), nsp(&named)).unwrap();
    // and another dump of it, a version apart, whose file name says nothing
    let named_again = switch::Title {
        version: 1,
        rated: &[Board::Cero, Board::Esrb, Board::Pegi],
        ..named
    };
    std::fs::write(system_directory.join("named again.nsp"), nsp(&named_again)).unwrap();
    // and its update and DLC, whose file names say nothing
    let named_update = switch::Title {
        title_id: 0x0100_0000_0004_0800,
        title_type: PATCH,
        version: 0x10000,
        ..named
    };
    std::fs::write(
        system_directory.join("named update.nsp"),
        nsp(&named_update),
    )
    .unwrap();
    let named_dlc = switch::Title {
        title_id: 0x0100_0000_0004_1001,
        title_type: ADD_ON_CONTENT,
        nacp: None,
        ..named
    };
    std::fs::write(system_directory.join("named dlc.nsp"), nsp(&named_dlc)).unwrap();
    // and a DLC of the first, with no NACP of its own
    let dlc = switch::Title {
        title_id: 0x0100_0000_0001_1001,
        title_type: ADD_ON_CONTENT,
        nacp: None,
        ..world
    };
    std::fs::write(system_directory.join("dlc.nsp"), nsp(&dlc)).unwrap();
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

    // then each takes its region from its ratings, unless its file name has
    // one, and its languages from its NACP when it has several
    let dat_path = dat_directory.join("Test System (42).dat");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let dat_path = dat_directory.join("Test System (DLC) (42).dat");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let dat_path = dat_directory.join("Test System (Updates) (42).dat");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let games = find_games(&mut env.connection).await;
    let game = |prefix: &str| {
        games
            .iter()
            .find(|game| game.name.starts_with(prefix))
            .unwrap_or_else(|| {
                panic!(
                    "{prefix} not in {:?}",
                    games.iter().map(|game| &game.name).collect::<Vec<_>>()
                )
            })
    };
    let world = game("Test Game [0100000000010000]");
    assert_eq!(
        world.name,
        "Test Game [0100000000010000] (World) (En,Ja,Fr)"
    );
    assert_eq!(languages(&world.name), ["En", "Ja", "Fr"]);
    let west = game("Test Game [0100000000020000]");
    assert_eq!(west.name, "Test Game [0100000000020000] (USA, Europe)");
    assert_eq!(west.regions, "US-EU");
    let australia = game("Test Game [0100000000030000]");
    assert_eq!(australia.name, "Test Game [0100000000030000] (Australia)");
    assert_eq!(australia.regions, "AU");
    let asia = game("Test Game [0100000000050000]");
    assert_eq!(
        asia.name,
        "Test Game [0100000000050000] (Korea, Taiwan) (De,Es,It,Nl,Pt,Ru,Ko,Zh)"
    );
    assert_eq!(asia.regions, "KR-TW");
    assert_eq!(
        languages(&asia.name),
        ["De", "Es", "It", "Nl", "Pt", "Ru", "Ko", "Zh"]
    );
    let fallback = game("Test Game [0100000000060000]");
    assert_eq!(
        fallback.name,
        "Test Game [0100000000060000] (Brazil, Russia)"
    );
    assert_eq!(fallback.regions, "BR-RU");
    assert_eq!(
        game("Test Game [0100000000040000]").name,
        "Test Game [0100000000040000] (Japan)"
    );
    // another dump of the game keeps its own ratings' region
    assert!(
        games
            .iter()
            .any(|game| game.name == "Test Game [0100000000040000] (World)")
    );
    // its update and DLC follow the game's region, not their ratings'
    assert!(
        game("Test Game [0100000000040800]")
            .name
            .starts_with("Test Game [0100000000040800] (Japan) (Update)")
    );
    assert_eq!(
        game("Test Game [0100000000041001]").name,
        "Test Game [0100000000041001] (Japan) (DLC)"
    );
    assert_eq!(
        game("Test Game [0100000000011001]").name,
        "Test Game [0100000000011001] (World) (En,Ja,Fr) (DLC)"
    );
}
