use super::*;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";
const GAMMA: &str = "Gamma (Japan)";

/// Two games share a file that each wants in another folder, and a third game's
/// file goes to its place: sorts them, and checks that each game has its own in
/// `expected`, the third game's not taken for the shared one.
async fn check(another_file_at_the_first_place: bool, expected: [&str; 3]) {
    // given
    let (mut env, _) = library(&[
        (ALPHA, "shared", "1.rom"),
        (BETA, "shared", "1.rom"),
        (GAMMA, "g", "Old/1.rom"),
    ])
    .await;
    assert_eq!(env.romfiles().await.len(), 2);
    let system = env.system().await;
    let place = env.system_directory(&system).await.join("1G1R/1.rom");
    if another_file_at_the_first_place {
        std::fs::create_dir(place.parent().unwrap()).unwrap();
        std::fs::write(&place, b"another file").unwrap();
    }

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "JP"])
        .await
        .unwrap();

    // then
    let [alpha, beta, gamma] = expected;
    assert_places(&mut env, &[(ALPHA, alpha), (BETA, beta), (GAMMA, gamma)]).await;
    if another_file_at_the_first_place {
        assert_eq!(std::fs::read(&place).unwrap(), b"another file");
    }
}

#[tokio::test]
async fn test_file_waiting_for_its_place() {
    check(false, ["1G1R/1.rom", "Trash/1.rom", "1.rom"]).await;
}

#[tokio::test]
async fn test_file_waiting_for_its_place_and_the_first_taken() {
    check(true, ["1.rom", "Trash/1.rom", "Old/1.rom"]).await;
}
