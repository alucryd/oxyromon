use super::*;
use crate::test_support::RecordingTerm;

const X: &[u8] = b"The ROM several games list";
const Y: &[u8] = b"Another ROM";
const Z: &[u8] = b"A third ROM";

#[tokio::test]
async fn two_renamed_games() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("A", &[("a.rom", X)]), ("B", &[("b.rom", X)])], &[]).await;

        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        let games: [GameRoms<'_>; 2] = [("C", &[("c.rom", X)]), ("D", &[("d.rom", X)])];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_complete(&mut env, &[("c.rom", X), ("d.rom", X)]).await;
        assert!(!term.contents().contains("Multiple matches"));
    }
}

/// The file follows its game, not the one that lacked it already, whatever their names.
#[tokio::test]
async fn beside_a_game_without_files() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(
            &[("Game", &[("game.rom", X)])],
            &[("Game 2", &[("game 2.rom", X)])],
        )
        .await;

        // when
        let games: [GameRoms<'_>; 2] = [
            ("Renamed", &[("renamed.rom", X)]),
            ("Game 2", &[("game 2.rom", X)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["Renamed"]);
        assert_files(&mut env, &[("renamed.rom", X)], &[]).await;
    }
}

/// A game of the same ROM and one more is another game, whatever its name.
#[tokio::test]
async fn beside_a_larger_game() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("Game", &[("game.rom", X)])], &[]).await;

        // when
        let games: [GameRoms<'_>; 2] = [
            ("Renamed", &[("renamed.rom", X)]),
            ("Game 2", &[("game 2.rom", X), ("more.rom", Y)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["Renamed"]);
        assert_files(&mut env, &[("renamed.rom", X)], &[]).await;
    }
}

#[tokio::test]
async fn only_rom_renamed_in_its_game() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("Game", &[("a.rom", X)])], &[]).await;

        // when
        let games: [GameRoms<'_>; 2] = [("Game", &[("c.rom", X)]), ("Game 2", &[("a.rom", X)])];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["Game"]);
        assert_files(&mut env, &[("c.rom", X)], &[]).await;
    }
}

#[tokio::test]
async fn renamed_in_its_game() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("Game", &[("a.rom", X), ("b.rom", Y)])], &[]).await;

        // when
        let games: [GameRoms<'_>; 2] = [
            ("Game", &[("c.rom", X), ("b.rom", Y)]),
            ("Another", &[("a.rom", X)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["Game"]);
        assert_files(&mut env, &[("b.rom", Y), ("c.rom", X)], &[]).await;
    }
}

/// Two copies for three games: they go to those the user had.
#[tokio::test]
async fn fewer_copies_than_games() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(
            &[
                ("A", &[("a1.rom", X), ("a2.rom", Y)]),
                ("B", &[("b1.rom", X), ("b2.rom", Z)]),
            ],
            &[],
        )
        .await;

        // when
        let games: [GameRoms<'_>; 3] = [
            ("C", &[("c1.rom", X), ("c2.rom", Y)]),
            ("A B", &[("a1.rom", X), ("b2.rom", b"one more")]),
            ("D", &[("d1.rom", X), ("d2.rom", Z)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["C", "D"]);
        assert_files(
            &mut env,
            &[("c1.rom", X), ("c2.rom", Y), ("d1.rom", X), ("d2.rom", Z)],
            &[],
        )
        .await;
    }
}

#[tokio::test]
async fn more_copies_than_games() {
    // given
    let mut env = library_beside(
        &[
            ("A", &[("a.rom", X)]),
            ("B", &[("b.rom", X)]),
            ("C", &[("c.rom", X)]),
        ],
        &[],
    )
    .await;

    // when
    let games: [GameRoms<'_>; 2] = [("D", &[("d.rom", X)]), ("E", &[("e.rom", X)])];
    update_games(&mut env, &games, false).await;

    // then
    assert_eq!(complete_games(&mut env).await, ["D", "E"]);
    assert_files(
        &mut env,
        &[("Trash/c.rom", X), ("d.rom", X), ("e.rom", X)],
        &[],
    )
    .await;
}

/// One of two copies goes where the other one still is.
#[tokio::test]
async fn at_the_place_of_a_copy() {
    for place in ["a.rom", "b.rom"] {
        // given
        let mut env = library_beside(&[("A", &[("a.rom", X)]), ("B", &[("b.rom", X)])], &[]).await;

        // when
        update_games(&mut env, &[("C", &[(place, X)])], false).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["C"]);
        let mut files: Vec<NamedFile<'_>> = vec![(place, X)];
        // the file that moves to the other's place replaces it, as it is the same
        if place == "a.rom" {
            files.insert(0, ("Trash/b.rom", X));
        }
        assert_files(&mut env, &files, &[]).await;
    }
}

/// Two new games have the files of a dropped one, and nothing tells them apart: the files all
/// go to the same one.
#[tokio::test]
async fn two_games_alike() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("Game", &[("a.rom", X), ("b.rom", Y)])], &[]).await;

        // when
        let games: [GameRoms<'_>; 2] = [
            ("1", &[("1.rom", X), ("4.rom", Y)]),
            ("2", &[("2.rom", X), ("3.rom", Y)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await.len(), 1);
    }
}

/// Nothing but the old game's name tells them apart: the closest one is taken.
#[tokio::test]
async fn of_a_dropped_game() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("Title 1 (Europe)", &[("x.rom", X)])], &[]).await;

        // when
        let games: [GameRoms<'_>; 2] = [
            ("Another (Europe)", &[("x1.rom", X)]),
            ("Title One (Europe)", &[("y.rom", X)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["Title One (Europe)"]);
        assert_files(&mut env, &[("y.rom", X)], &[]).await;
    }
}
