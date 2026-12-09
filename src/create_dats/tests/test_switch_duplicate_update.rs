use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, PATCH, nsp};

#[tokio::test]
async fn test() {
    // given two copies of one update
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let names: &[(Language, &str)] = &[(Language::AmericanEnglish, "Test Game")];
    for file in ["First", "Second"] {
        std::fs::write(
            system_directory.join(format!("{file}.nsp")),
            nsp(&switch::Title {
                title_id: 0x0100_0000_0001_0800,
                application_id: 0x0100_0000_0001_0000,
                version: 0x10000,
                title_type: PATCH,
                nacp: Some((names, "1.0.1")),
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

    // then both go in the updates' DAT, one under its file's name
    let updates =
        std::fs::read_to_string(dat_directory.join("Test System (Updates) (42).dat")).unwrap();
    assert_eq!(
        updates
            .matches(r#"<game name="Test Game [0100000000010800] (Update) (v1.0.1)">"#)
            .count(),
        1,
        "{updates}"
    );
    assert!(
        updates.contains(r#"<game name="First">"#) || updates.contains(r#"<game name="Second">"#),
        "{updates}"
    );
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    assert!(!dat.contains("<game "), "{dat}");
}
