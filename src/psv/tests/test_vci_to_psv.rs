use super::*;

#[tokio::test]
async fn test() {
    // given a VCI dump, bytes past its image as a dumper writes them, imported
    let mut env = TestEnv::new().await;
    let card = vita::card();
    setup(&mut env, "Sony - PlayStation Vita (VCI)", "img", &card.img).await;
    let dump_bytes = vita::vci(&card.img, 4096);
    let dump = stage(&env, "dump.vci", &dump_bytes);
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;
    let expected = env.tmp_directory.join("expected.psv");
    psv_rs::vci_to_psv(&path, &expected, &mut |_| {}).unwrap();
    let expected = std::fs::read(&expected).unwrap();
    let exported = env.tmp_directory.join("exported");
    std::fs::create_dir(&exported).unwrap();
    let psv = exported.join("Test Game (USA).psv");

    // when it is exported to PSV, then converted to ORE and exported again
    // then each time it is the PSVgameSD dump of the card, the library untouched
    for format in ["VCI", "ORE"] {
        if format == "ORE" {
            env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
        }
        env.run(&[
            "export-roms",
            "-f",
            "PSV",
            "-s",
            "%Vita%",
            "-d",
            exported.to_str().unwrap(),
        ])
        .await
        .unwrap();
        assert_eq!(std::fs::read(&psv).unwrap(), expected, "from {format}");
        std::fs::remove_file(&psv).unwrap();
    }
    assert_eq!(env.romfiles().await.len(), 1);
}
