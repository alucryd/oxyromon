use super::*;
use crate::config::{CUSTOM_SYSTEM, get_bool};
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
                languages: &[],
                rated: &[],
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
                languages: &[],
                rated: &[],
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
                languages: &[],
                rated: &[],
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

    // then each is named after its title, the update and the DLC in DATs of
    // their own, with no parent across them
    let read = |name: &str| std::fs::read_to_string(dat_directory.join(name)).unwrap();
    let dat = read("Test System (42).dat");
    for expected in [
        r#"<game name="Test Game - Colour [0100000000010000]">"#,
        // the copy, listed first, gets the title's name, the other its file's
        r#"<game name="game">"#,
    ] {
        assert!(dat.contains(expected), "{expected} not in {dat}");
    }
    let updates = read("Test System (Updates) (42).dat");
    for expected in [
        "<name>Test System (Updates)</name>",
        r#"<game name="Test Game - Colour [0100000000010800] (Update) (v1.0.2)">"#,
        "<serial>0100000000010800</serial>",
        "<version>131072</version>",
        r#"<rom name="update.nsp""#,
    ] {
        assert!(updates.contains(expected), "{expected} not in {updates}");
    }
    let dlcs = read("Test System (DLC) (42).dat");
    let expected = r#"<game name="Test Game - Colour [0100000000011001] (DLC)">"#;
    assert!(dlcs.contains(expected), "{expected} not in {dlcs}");
    for dat in [&dat, &updates, &dlcs] {
        assert!(!dat.contains("cloneof"), "{dat}");
    }

    // and the DATs import as three systems
    for name in [
        "Test System (42).dat",
        "Test System (Updates) (42).dat",
        "Test System (DLC) (42).dat",
    ] {
        let path = dat_directory.join(name);
        env.run(&["import-dats", path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), 4);
    assert!(games.iter().all(|game| game.parent_id.is_none()));
    let update = games
        .iter()
        .find(|game| game.name.contains("(Update)"))
        .unwrap();
    assert_eq!(update.version.as_deref(), Some("131072"));
    assert_eq!(update.serials.0, ["0100000000010800"]);
    let systems: std::collections::HashSet<i64> = games.iter().map(|game| game.system_id).collect();
    assert_eq!(systems.len(), 3);
    // which an import adds new files to
    for system_id in systems {
        assert!(get_bool(&mut env.connection, CUSTOM_SYSTEM, Some(system_id)).await);
    }
}
