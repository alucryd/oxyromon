use super::*;
use crate::test_support::synthetic_bytes;

/// Two games list the sheet as it is: it goes to one of them. Rewritten for the game
/// that has its track, the sheet they list would be lost.
#[tokio::test]
async fn listed_as_it_is() {
    for is_reversed in [false, true] {
        // given
        let [x, y, z] = [1, 2, 3].map(|seed| synthetic_bytes(20 * 2352, seed, 1));
        let sheet = one_track_sheet("x", "A.bin");
        let mut env = library_beside(&[("A", &[("A.cue", &sheet), ("A.bin", &x)])], &[]).await;

        // when
        let renamed_sheet = one_track_sheet("x", "B.bin");
        let games: [GameRoms<'_>; 3] = [
            ("B", &[("B.cue", &renamed_sheet), ("B.bin", &x)]),
            ("A 2", &[("A 2.cue", &sheet), ("A 2.bin", &y)]),
            ("Another", &[("Another.cue", &sheet), ("Another.bin", &z)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_files(&mut env, &[("A 2.cue", &sheet), ("B.bin", &x)], &[]).await;
    }
}

/// Two discs of the same track, whose sheets differ: each sheet is rewritten for the game
/// its track went to.
#[tokio::test]
async fn of_identical_tracks() {
    for is_reversed in [false, true] {
        // given
        let x = synthetic_bytes(20 * 2352, 1, 1);
        let sheet = |remark: &str, name: &str| one_track_sheet(remark, &format!("{name}.bin"));
        let (sheet_a, sheet_b) = (sheet("a", "Disc A"), sheet("b", "Disc B"));
        let mut env = library_beside(
            &[
                ("Disc A", &[("Disc A.cue", &sheet_a), ("Disc A.bin", &x)]),
                ("Disc B", &[("Disc B.cue", &sheet_b), ("Disc B.bin", &x)]),
            ],
            &[],
        )
        .await;

        // when
        let (sheet_a, sheet_b) = (sheet("a", "The Disc A"), sheet("b", "The Disc B"));
        let games: [GameRoms<'_>; 2] = [
            (
                "The Disc A",
                &[("The Disc A.cue", &sheet_a), ("The Disc A.bin", &x)],
            ),
            (
                "The Disc B",
                &[("The Disc B.cue", &sheet_b), ("The Disc B.bin", &x)],
            ),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_complete(
            &mut env,
            &[
                ("The Disc A.bin", &x),
                ("The Disc A.cue", &sheet_a),
                ("The Disc B.bin", &x),
                ("The Disc B.cue", &sheet_b),
            ],
        )
        .await;
    }
}
