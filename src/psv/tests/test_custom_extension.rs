use super::*;

#[tokio::test]
async fn test() {
    let card = vita::card();

    // given a BlackFin DAT imported with a custom extension
    let mut env = TestEnv::new().await;
    let blackfin = vita::blackfin(&card.img);
    let system = "Sony - PlayStation Vita (BlackFinPSV)";
    setup_with(&mut env, system, "psv", &blackfin, &["-e", "vita"]).await;
    let dump = stage(&env, "dump.psv", &blackfin);
    // when its dump is imported, then it takes the custom extension, as any
    let path = import_check_and_sort(&mut env, &dump, &blackfin).await;
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).vita");

    // given a PSVgameSD DAT imported with one
    let mut env = TestEnv::new().await;
    let psv = vita::psv(&card.img, b"PSV\0");
    let system = "Sony - PlayStation Vita (PSVgameSD)";
    setup_with(&mut env, system, "img", &card.img, &["-e", "vita"]).await;
    let dump = stage(&env, "dump.psv", &psv);
    // when a PSVgameSD dump is imported, then it keeps its own, as its
    // header is no image's
    let path = import_check_and_sort(&mut env, &dump, &psv).await;
    assert_eq!(path.file_name().unwrap(), "Test Game (USA).psv");
}
