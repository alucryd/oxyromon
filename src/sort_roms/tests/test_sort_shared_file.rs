use super::*;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";
const GAMMA: &str = "Gamma (Japan)";

/// Two games share a file that each wants in another folder, and a third game's
/// file goes to its place: sorts them, and checks that the run stops once the
/// shared file has gone to one of the two, without taking the third game's for it.
async fn check(another_file_at_the_other_place: bool) {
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
    if another_file_at_the_other_place {
        std::fs::create_dir(place.parent().unwrap()).unwrap();
        std::fs::write(&place, b"another file").unwrap();
    }

    // when
    let result = env
        .run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "JP"])
        .await;

    // then each game still has its ROM
    assert_places(
        &mut env,
        &[
            (ALPHA, "Trash/1.rom"),
            (BETA, "Trash/1.rom"),
            (GAMMA, "1.rom"),
        ],
    )
    .await;
    assert_eq!(place.exists(), another_file_at_the_other_place);
    let error = result.unwrap_err().to_string();
    assert!(error.contains("has already moved it"), "{error}");
}

#[tokio::test]
async fn test_file_waiting_for_its_place() {
    check(false).await;
}

#[tokio::test]
async fn test_file_waiting_for_its_place_and_the_other_taken() {
    check(true).await;
}
