use super::*;

#[tokio::test]
async fn test() {
    // given a BlackFin DAT, which lists the whole card as a .psv
    let mut env = TestEnv::new().await;
    let card = vita::card();
    let dump_bytes = vita::blackfin(&card.img);
    setup(
        &mut env,
        "Sony - PlayStation Vita (BlackFinPSV)",
        "psv",
        &dump_bytes,
    )
    .await;
    let dump = stage(&env, "dump.psv", &dump_bytes);

    // when its dump, a .psv with no PSV header, is imported
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;

    // then it is matched whole, as it is
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).psv");

    // and archives as any original file
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1);
    assert!(romfiles[0].path.ends_with("Test Game (USA).zip"));
}
