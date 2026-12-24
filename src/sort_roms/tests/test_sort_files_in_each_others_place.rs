use super::*;
use itertools::Itertools;

const GAMES: [&str; 3] = ["Alpha (USA)", "Beta (Europe)", "Gamma (Japan)"];
const REGIONS: [&str; 3] = ["US", "EU", "JP"];
/// Where a sort puts the 1G1R game, the one kept and the one ignored, and a place
/// that is no game's.
const PLACES: [&str; 4] = ["1G1R/1.rom", "1.rom", "Trash/1.rom", "Old/1.rom"];

async fn library_at(places: &[&str]) -> (TestEnv, RecordingTerm) {
    let games: Vec<(&str, &str, &str)> = GAMES
        .iter()
        .zip(places)
        .map(|(game, place)| (*game, *game, *place))
        .collect();
    library(&games).await
}

#[tokio::test]
async fn test_file_about_to_move() {
    // given a file that goes where another is, which goes where a third is
    let (mut env, term) = library_at(&["1.rom", "1G1R/1.rom", "Old/1.rom"]).await;

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "JP"])
        .await
        .unwrap();

    // then each leaves before the next takes its place
    assert_places(
        &mut env,
        &[
            (GAMES[0], "1G1R/1.rom"),
            (GAMES[1], "Trash/1.rom"),
            (GAMES[2], "1.rom"),
        ],
    )
    .await;
    let output = term.contents();
    assert!(!output.contains("already taken"), "{output}");
}

#[tokio::test]
async fn test_swap() {
    // given two files in each other's place, and a third to move
    let (mut env, term) = library_at(&["1.rom", "1G1R/1.rom", "Old/1.rom"]).await;

    // when, twice
    for _ in 0..2 {
        env.run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "EU"])
            .await
            .unwrap();

        // then these two stay, and the third moves
        assert_places(
            &mut env,
            &[
                (GAMES[0], "1.rom"),
                (GAMES[1], "1G1R/1.rom"),
                (GAMES[2], "Trash/1.rom"),
            ],
        )
        .await;
    }
    let output = term.contents();
    for (place, romfile) in [("1G1R/1.rom", "1.rom"), ("1.rom", "1G1R/1.rom")] {
        assert_eq!(
            output
                .matches(&format!(
                    "Test System/{place}\" is already taken, leaving \"Test System/{romfile}\" where it is"
                ))
                .count(),
            2,
            "{output}"
        );
    }
}

/// Wherever the files are and wherever they go, all are kept, and a file moves
/// if its place is free, or gets free once others have moved.
#[tokio::test]
async fn test_every_order() {
    for start in PLACES.into_iter().permutations(GAMES.len()) {
        let (mut env, _) = library_at(&start).await;
        // the files stay where the last sort put them: the next starts there
        for goals in (0..GAMES.len()).permutations(GAMES.len()) {
            // given
            let before = places(&mut env).await;
            let mut expected = before.clone();
            loop {
                let next = GAMES.iter().zip(&goals).find(|(game, goal)| {
                    !expected.values().contains(&PLACES[**goal].to_owned())
                        && expected[**game] != PLACES[**goal]
                });
                let Some((game, goal)) = next else { break };
                expected.insert((*game).to_owned(), PLACES[*goal].to_owned());
            }
            let region = |goal: usize| REGIONS[goals.iter().position(|g| *g == goal).unwrap()];

            // when
            env.run(&["sort-roms", "-a", "-y", "-o", region(0), "-r", region(1)])
                .await
                .unwrap();

            // then
            assert_eq!(places(&mut env).await, expected, "{before:?} to {goals:?}");
        }
    }
}
