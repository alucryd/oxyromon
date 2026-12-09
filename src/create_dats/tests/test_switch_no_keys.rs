use super::*;
use crate::test_support::TestEnv;
use test_support::switch::{self, APPLICATION, nsp};

#[tokio::test]
async fn test() {
    // given an NSP, and no Switch keys
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    std::fs::write(
        system_directory.join("Test Game (USA).nsp"),
        nsp(&switch::Title {
            title_id: 0x0100_0000_0001_0000,
            application_id: 0x0100_0000_0001_0000,
            version: 0,
            title_type: APPLICATION,
            nacp: None,
            languages: &[],
            rated: &[],
        }),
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
        || Err(nsz_rs::Error::MissingKey("header_key".into())),
    )
    .await
    .unwrap();

    // then it is named after its file
    let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
    assert!(dat.contains(r#"<game name="Test Game (USA)">"#), "{dat}");
    assert!(!dat.contains("<serial>"), "{dat}");
}
