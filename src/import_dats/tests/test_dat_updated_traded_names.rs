use super::*;
use crate::test_support::RecordingTerm;

const X: &[u8] = b"The first game's ROM";
const Y: &[u8] = b"The second game's ROM";
const Z: &[u8] = b"The third game's ROM";

/// Updates a library of three games, their ROMs named `a.rom`, `b.rom` and
/// `c.rom`, to a DAT that gives them these `names`, in both orders.
async fn assert_follow(names: [&str; 3]) {
    for is_reversed in [false, true] {
        // given
        let mut env = library_of(&[
            ("Game 1", &[("a.rom", X)]),
            ("Game 2", &[("b.rom", Y)]),
            ("Game 3", &[("c.rom", Z)]),
        ])
        .await;

        // when
        let games: [GameRoms<'_>; 3] = [
            ("Game 1", &[(names[0], X)]),
            ("Game 2", &[(names[1], Y)]),
            ("Game 3", &[(names[2], Z)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_complete(&mut env, &[(names[0], X), (names[1], Y), (names[2], Z)]).await;
    }
}

#[tokio::test]
async fn two_games() {
    assert_follow(["b.rom", "a.rom", "c.rom"]).await;
}

#[tokio::test]
async fn chain_of_three() {
    assert_follow(["b.rom", "c.rom", "d.rom"]).await;
}

#[tokio::test]
async fn cycle_of_three() {
    assert_follow(["b.rom", "c.rom", "a.rom"]).await;
}

#[tokio::test]
async fn roms_of_one_game() {
    // given
    let mut env = library_of(&[("Game", &[("a.rom", X), ("b.rom", Y), ("c.rom", Z)])]).await;

    // when
    update_games(
        &mut env,
        &[("Game", &[("a.rom", Y), ("b.rom", X), ("c.rom", Z)])],
        false,
    )
    .await;

    // then
    assert_complete(&mut env, &[("a.rom", Y), ("b.rom", X), ("c.rom", Z)]).await;
}

/// A file the DAT no longer lists goes to the trash at once, and one that gets its
/// place in the end is not last said to have been refused.
#[tokio::test]
async fn beside_a_dropped_game() {
    // given
    let mut env = library_of(&[
        ("Game 1", &[("a.rom", X)]),
        ("Game 2", &[("b.rom", Y)]),
        ("Game 3", &[("c.rom", Z)]),
    ])
    .await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    let games: [GameRoms<'_>; 2] = [("Game 1", &[("b.rom", X)]), ("Game 2", &[("a.rom", Y)])];
    update_games(&mut env, &games, false).await;

    // then
    assert_files(
        &mut env,
        &[("a.rom", Y), ("b.rom", X), ("Trash/c.rom", Z)],
        &[],
    )
    .await;
    let output = term.contents();
    assert_eq!(output.matches("Processing \"c.rom\"").count(), 1);
    assert_eq!(output.matches("Processing \"b.rom\"").count(), 1);
    let refused = output.rfind("is already there").unwrap();
    assert!(output.rfind("Processing \"a.rom\"").unwrap() > refused);
}
