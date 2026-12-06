use super::*;

#[tokio::test]
async fn test() {
    // given a PSVgameSD DAT, which lists a card's image alone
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

    // when its dump, the image behind PSVgameSD's header, is imported
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;

    // then it is kept whole, named after the image with its own extension
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).psv");

    // and archiving leaves it be, as it is no image alone, unchecked too,
    // which would otherwise keep an archive of the header and the image
    env.run(&["convert-roms", "-f", "ZIP", "-a", "--no-check"])
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), dump_bytes);
    assert_eq!(env.romfiles().await.len(), 1);
}
