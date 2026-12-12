use super::*;
use crate::test_support::TestEnv;
use test_support::vita;

#[tokio::test]
async fn test() {
    // given a VCI dump, its image behind a header and bytes past it, and a
    // BlackFin dump, the whole card
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Sony - PlayStation Vita (VCI)");
    std::fs::create_dir(&system_directory).unwrap();
    let card = vita::card();
    let mut vci = vita::psv(&card.img, b"VCI\0");
    vci.extend(vec![0u8; 4096]);
    std::fs::write(system_directory.join("Game A.vci"), &vci).unwrap();
    let blackfin = vita::blackfin(&card.img);
    std::fs::write(system_directory.join("Game B (USA).psv"), &blackfin).unwrap();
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

    // then the VCI is listed as the image it holds, as an IMG, as import-roms
    // hashes it, and the BlackFin dump whole, each with its title ID
    let dat = std::fs::read_to_string(dat_directory.join("Sony - PlayStation Vita (VCI) (42).dat"))
        .unwrap();
    let image_sha1 = to_hex(&Sha1::digest(&card.img));
    assert!(
        dat.contains(&format!(
            r#"<rom name="Game A.img" size="{}" "#,
            card.img.len()
        )) && dat.contains(&image_sha1),
        "{dat}"
    );
    let blackfin_sha1 = to_hex(&Sha1::digest(&blackfin));
    assert!(
        dat.contains(&format!(
            r#"<rom name="Game B (USA).psv" size="{}" "#,
            blackfin.len()
        )) && dat.contains(&blackfin_sha1),
        "{dat}"
    );
    assert_eq!(
        dat.matches(&format!("<serial>{}</serial>", vita::TITLE_ID))
            .count(),
        2,
        "{dat}"
    );
    // and neither takes a region, the fixture's title ID naming none
    assert!(dat.contains(r#"<game name="Game A">"#), "{dat}");
    assert!(dat.contains(r#"<game name="Game B (USA)">"#), "{dat}");
}
