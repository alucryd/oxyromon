use super::*;

#[tokio::test]
async fn test() {
    // given a PSVgameSD dump, the image behind PSVgameSD's header
    let mut env = TestEnv::new().await;
    let card = vita::card();
    setup(
        &mut env,
        "Sony - PlayStation Vita (PSVgameSD)",
        "img",
        &card.img,
    )
    .await;
    let dump_bytes = vita::psv(&card.img, b"PSV\0");
    let dump = stage(&env, "dump.psv", &dump_bytes);
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;

    // when it is converted to ORE
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then the ORE holds it whole, and is matched by the image it holds
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1);
    assert!(romfiles[0].path.ends_with("Test Game (USA).ore"));
    assert!(!path.exists());
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(env.romfiles().await.len(), 1, "check-roms kept it");

    // and archiving leaves it be, as it is no image alone
    env.run(&["convert-roms", "-f", "ZIP", "-a", "--no-check"])
        .await
        .unwrap();
    assert!(env.romfiles().await[0].path.ends_with(".ore"));

    // and it comes back as the dump it was, under its own extension
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1);
    assert!(
        romfiles[0].path.ends_with("Test Game (USA).psv"),
        "{}",
        romfiles[0].path
    );
    assert_eq!(std::fs::read(&path).unwrap(), dump_bytes);
}
