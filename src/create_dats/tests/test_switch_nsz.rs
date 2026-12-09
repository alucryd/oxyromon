use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use nsz_rs::pipeline::{Compression, compress_nsp};
use test_support::switch::{self, APPLICATION, nsp};

#[tokio::test]
async fn test() {
    // given the same title as an NSP and as an NSZ
    let mut env = TestEnv::new().await;
    let nsp_directory = env.tmp_directory.join("NSP").join("Test System");
    let nsz_directory = env.tmp_directory.join("NSZ").join("Test System");
    std::fs::create_dir_all(&nsp_directory).unwrap();
    std::fs::create_dir_all(&nsz_directory).unwrap();
    let nsp_path = nsp_directory.join("Test Game.nsp");
    std::fs::write(
        &nsp_path,
        nsp(&switch::Title {
            title_id: 0x0100_0000_0001_0000,
            application_id: 0x0100_0000_0001_0000,
            version: 0,
            title_type: APPLICATION,
            nacp: Some((&[(Language::AmericanEnglish, "Test Game")], "1.0.0")),
            languages: &[],
            rated: &[],
        }),
    )
    .unwrap();
    let compression = Compression {
        level: 3,
        ldm: false,
        block_size_exponent: None,
    };
    compress_nsp(
        &nsp_path,
        &nsz_directory.join("Test Game.nsz"),
        || Ok(switch::keys()),
        &compression,
        false,
        &mut |_| {},
    )
    .unwrap();

    // when
    let mut games = vec![];
    for directory in [&nsp_directory, &nsz_directory] {
        let dat_directory = directory.parent().unwrap().join("DAT");
        create_dat(
            &mut env.connection,
            &env.progress_bar,
            directory,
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
        let dat = std::fs::read_to_string(dat_directory.join("Test System (42).dat")).unwrap();
        let start = dat.find("<game ").unwrap();
        let end = dat.find("</game>").unwrap();
        games.push(dat[start..end].to_string());
    }

    // then the NSZ is listed as its NSP
    assert!(
        games[0].contains(r#"<game name="Test Game [0100000000010000]">"#),
        "{}",
        games[0]
    );
    assert_eq!(games[0], games[1]);
}
