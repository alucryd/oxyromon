use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, APPLICATION, PATCH, nsp_of};

#[tokio::test]
async fn test() {
    // given an NSP holding a game and its update
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let names: &[(Language, &str)] = &[(Language::AmericanEnglish, "Test Game")];
    std::fs::write(
        system_directory.join("Test Game (Merged).nsp"),
        nsp_of(&[
            switch::Title {
                title_id: 0x0100_0000_0001_0000,
                application_id: 0x0100_0000_0001_0000,
                version: 0,
                title_type: APPLICATION,
                nacp: Some((names, "1.0.0")),
                languages: &[],
                rated: &[],
            },
            switch::Title {
                title_id: 0x0100_0000_0001_0800,
                application_id: 0x0100_0000_0001_0000,
                version: 0x10000,
                title_type: PATCH,
                nacp: Some((names, "1.0.1")),
                languages: &[],
                rated: &[],
            },
        ]),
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

    // then it is named after its file
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    assert!(dat.contains(r#"<game name="Test Game (Merged)">"#), "{dat}");
    assert!(!dat.contains("<serial>"), "{dat}");
}
