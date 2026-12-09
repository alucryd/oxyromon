use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, APPLICATION, nsp};

#[tokio::test]
async fn test() {
    // given two dumps of one game, its application versions apart
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let names: &[(Language, &str)] = &[(Language::AmericanEnglish, "Test Game")];
    for (file, version) in [("First", 0), ("Second", 0x10000)] {
        std::fs::write(
            system_directory.join(format!("{file}.nsp")),
            nsp(&switch::Title {
                title_id: 0x0100_0000_0001_0000,
                application_id: 0x0100_0000_0001_0000,
                version,
                title_type: APPLICATION,
                nacp: Some((names, "1.0.0")),
                languages: &[],
                rated: &[],
            }),
        )
        .unwrap();
    }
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

    // then only one takes the game's name, the other its file's
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    assert_eq!(
        dat.matches(r#"<game name="Test Game [0100000000010000]">"#)
            .count(),
        1,
        "{dat}"
    );
    assert!(
        dat.contains(r#"<game name="First">"#) || dat.contains(r#"<game name="Second">"#),
        "{dat}"
    );
}
