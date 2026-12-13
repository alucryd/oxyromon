use super::*;

#[tokio::test]
async fn test() {
    // given a VCI dump of a card holding a game and its license, imported,
    // and a bind key, made up
    let mut env = TestEnv::new().await;
    let card = game_card();
    setup(&mut env, "Sony - PlayStation Vita (VCI)", "img", &card.img).await;
    let dump_bytes = vita::vci(&card.img, 4096);
    let dump = stage(&env, "dump.vci", &dump_bytes);
    import_check_and_sort(&mut env, &dump, &dump_bytes).await;
    data_directory(&env, true);
    let exported = env.tmp_directory.join("exported");
    std::fs::create_dir(&exported).unwrap();
    let app = exported.join(TITLE_ID);

    // when it is exported to NoNpDrm, then converted to ORE and exported again
    // then each time its game is there, with a license, the library untouched
    for format in ["VCI", "ORE"] {
        if format == "ORE" {
            env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
        }
        export(&mut env, &exported).await;
        assert_eq!(
            std::fs::read(app.join("eboot.bin")).unwrap(),
            EBOOT,
            "from {format}"
        );
        let work = std::fs::read(app.join("sce_sys/package/work.bin")).unwrap();
        assert_eq!(work.len(), 512, "from {format}");
        std::fs::remove_dir_all(&app).unwrap();
    }
    assert_eq!(env.romfiles().await.len(), 1);
}

#[tokio::test]
async fn a_blackfin_dump_is_skipped() {
    // given a BlackFin dump, which holds no card keys, imported, and no
    // keys imported
    let mut env = TestEnv::new().await;
    let dump_bytes = vita::blackfin(&game_card().img);
    setup(
        &mut env,
        "Sony - PlayStation Vita (BlackFinPSV)",
        "psv",
        &dump_bytes,
    )
    .await;
    let dump = stage(&env, "dump.psv", &dump_bytes);
    import_check_and_sort(&mut env, &dump, &dump_bytes).await;
    data_directory(&env, false);
    let exported = env.tmp_directory.join("exported");
    std::fs::create_dir(&exported).unwrap();

    // when it is exported to NoNpDrm
    export(&mut env, &exported).await;

    // then nothing is written, and the export does not fail
    assert_eq!(std::fs::read_dir(&exported).unwrap().count(), 0);
}

#[tokio::test]
async fn an_image_alone_is_skipped() {
    // given a card's image alone, imported, and no keys imported
    let mut env = TestEnv::new().await;
    let img = game_card().img;
    setup(&mut env, "Sony - PlayStation Vita (PSVgameSD)", "img", &img).await;
    let dump = stage(&env, "dump.img", &img);
    import_check_and_sort(&mut env, &dump, &img).await;
    data_directory(&env, false);
    let exported = env.tmp_directory.join("exported");
    std::fs::create_dir(&exported).unwrap();

    // when it is exported to NoNpDrm
    export(&mut env, &exported).await;

    // then nothing is written, and the export does not fail
    assert_eq!(std::fs::read_dir(&exported).unwrap().count(), 0);
}

const TITLE_ID: &str = "PCSE00001";
const EBOOT: &[u8] = &[0x45; 5000];

/// A card holding a game, its param.sfo and its 512-byte license.
fn game_card() -> vita::Card {
    vita::game_card(&[
        (format!("app/{TITLE_ID}/eboot.bin"), EBOOT.to_vec()),
        (
            format!("app/{TITLE_ID}/sce_sys/param.sfo"),
            vita::param_sfo(Some("Test Game")),
        ),
        (
            format!("license/app/{TITLE_ID}/0123.rif"),
            (0..0x200).map(|i| i as u8).collect(),
        ),
    ])
}

/// A data directory of the test's own, a made-up bind key imported into
/// it if `key`.
fn data_directory(env: &TestEnv, key: bool) {
    let data_directory = env.tmp_directory.join("data");
    std::fs::create_dir(&data_directory).unwrap();
    if key {
        std::fs::write(
            data_directory.join(crate::import_keys::VITA_KEYS_FILE),
            format!("vita_bind_key = {}\n", "0A".repeat(16)),
        )
        .unwrap();
    }
    crate::config::TEST_DATA_DIRECTORY.set(Some(data_directory));
}

async fn export(env: &mut TestEnv, exported: &Path) {
    env.run(&[
        "export-roms",
        "-f",
        "NONPDRM",
        "-s",
        "%Vita%",
        "-d",
        exported.to_str().unwrap(),
    ])
    .await
    .unwrap();
}
