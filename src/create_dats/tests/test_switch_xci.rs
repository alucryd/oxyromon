use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, APPLICATION, PATCH, xci_of};

#[tokio::test]
async fn test() {
    // given a game card carrying its game and an update, and that game's two
    // later updates as NSPs
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let names: &[(Language, &str)] = &[(Language::AmericanEnglish, "Test Game")];
    let update = |version, display_version| switch::Title {
        title_id: 0x0100_0000_0001_0800,
        application_id: 0x0100_0000_0001_0000,
        version,
        title_type: PATCH,
        nacp: Some((names, display_version)),
        languages: &[],
        rated: &[],
    };
    std::fs::write(
        system_directory.join("test game [0100000000010000][v0].xci"),
        xci_of(
            &[
                switch::Title {
                    title_id: 0x0100_0000_0001_0000,
                    application_id: 0x0100_0000_0001_0000,
                    version: 0,
                    title_type: APPLICATION,
                    nacp: Some((names, "1.0.0")),
                    languages: &[],
                    rated: &[],
                },
                update(0x10000, "1.0.1"),
            ],
            false,
        ),
    )
    .unwrap();
    std::fs::write(
        system_directory.join("test game 1.0.2 [UPD].nsp"),
        switch::nsp(&update(0x20000, "1.0.2")),
    )
    .unwrap();
    std::fs::write(
        system_directory.join("test game 1.0.3 [UPD].nsp"),
        switch::nsp(&update(0x30000, "1.0.3")),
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

    // then the card is named after its game, and both updates are listed in
    // the updates DAT, each under its own name
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    assert!(
        dat.contains(r#"<game name="Test Game [0100000000010000]">"#),
        "{dat}"
    );
    assert!(dat.contains("<serial>0100000000010000</serial>"), "{dat}");
    let updates =
        std::fs::read_to_string(dat_directory.join("Test System (Updates) (42).dat")).unwrap();
    for version in ["1.0.2", "1.0.3"] {
        let expected =
            format!(r#"<game name="Test Game [0100000000010800] (Update) (v{version})">"#);
        assert!(updates.contains(&expected), "{expected} not in {updates}");
    }
}
