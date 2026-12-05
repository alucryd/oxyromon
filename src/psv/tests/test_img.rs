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
    let dump = stage(&env, "dump.img", &card.img);

    // when the image alone is imported
    let path = import_check_and_sort(&mut env, &dump, &card.img).await;

    // then it is matched as it is
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).img");
}
