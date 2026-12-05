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
    let dump_bytes = vita::psv(&card.img, b"VCI\0");
    let dump = stage(&env, "dump.vci", &dump_bytes);

    // when a VCI dump of it is imported
    let path = import_check_and_sort(&mut env, &dump, &dump_bytes).await;

    // then it is kept whole, as a .vci
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).vci");
}
