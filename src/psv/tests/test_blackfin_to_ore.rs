use super::*;

#[tokio::test]
async fn test() {
    // given a BlackFin dump, the whole card as its DAT lists it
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
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;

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

    // then it comes back as it was
    assert_eq!(std::fs::read(&path).unwrap(), dump_bytes);
}
