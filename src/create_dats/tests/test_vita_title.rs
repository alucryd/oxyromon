use super::*;
use crate::test_support::TestEnv;
use test_support::vita;

#[tokio::test]
async fn test() {
    // given a VCI dump of a card whose game's param.sfo names it, on two
    // lines and with trademark signs, its file name holding a region tag
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Sony - PlayStation Vita (VCI)");
    std::fs::create_dir(&system_directory).unwrap();
    let title = format!("app/{}", vita::TITLE_ID);
    let card = vita::game_card(&[
        (format!("{title}/eboot.bin"), vec![0x42; 1000]),
        (
            format!("{title}/sce_sys/param.sfo"),
            vita::param_sfo(Some("Test™ Game: Colour\nPlayStation®Vita")),
        ),
    ]);
    std::fs::write(
        system_directory.join("dump (Europe) (Rev 1).vci"),
        vita::psv(&card.img, b"VCI\0"),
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
        load_keys,
    )
    .await
    .unwrap();

    // then it is named after its title, on one line, the signs gone, with
    // its file name's region, its ROM keeping its file's name
    let dat = std::fs::read_to_string(dat_directory.join("Sony - PlayStation Vita (VCI) (42).dat"))
        .unwrap();
    assert!(
        dat.contains(r#"<game name="Test Game - Colour PlayStation Vita (Europe)">"#),
        "{dat}"
    );
    assert!(
        dat.contains(r#"<rom name="dump (Europe) (Rev 1).img""#),
        "{dat}"
    );
    assert!(
        dat.contains(&format!("<serial>{}</serial>", vita::TITLE_ID)),
        "{dat}"
    );
}
