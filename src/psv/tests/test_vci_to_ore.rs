use super::*;

#[tokio::test]
async fn test() {
    // given a DAT of VCI dumps, which No-Intro has none of, listing their
    // images as the PSVgameSD one does, and a VCI dump with bytes past its
    // image, as a dumper leaves them
    let mut env = TestEnv::new().await;
    let card = vita::card();
    setup(&mut env, "Sony - PlayStation Vita (VCI)", "img", &card.img).await;
    let mut dump_bytes = vita::psv(&card.img, b"VCI\0");
    dump_bytes.extend(vec![0u8; 4096]);
    let dump = stage(&env, "dump.vci", &dump_bytes);
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).vci");

    // when it is converted to ORE, checked, and back
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    assert!(
        env.romfiles().await[0]
            .path
            .ends_with("Test Game (USA).ore")
    );
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(env.romfiles().await.len(), 1, "check-roms kept it");
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then it comes back as it was, header and trailing bytes included
    assert_eq!(std::fs::read(&path).unwrap(), dump_bytes);
}
