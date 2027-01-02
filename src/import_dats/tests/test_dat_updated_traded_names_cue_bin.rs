use super::*;
use crate::test_support::synthetic_bytes;

/// The games trade their sheets' names alone: each is listed as it is, and only its
/// place is taken.
#[tokio::test]
async fn sheets_alone() {
    // given
    let (sheet_x, sheet_y) = (one_track_sheet("x", "X.bin"), one_track_sheet("y", "Y.bin"));
    let (x, y) = (
        synthetic_bytes(20 * 2352, 1, 1),
        synthetic_bytes(20 * 2352, 2, 1),
    );
    let mut env = library_of(&[
        ("A", &[("A.cue", &sheet_x), ("X.bin", &x)]),
        ("B", &[("B.cue", &sheet_y), ("Y.bin", &y)]),
    ])
    .await;

    // when
    let games: [GameRoms<'_>; 2] = [
        ("A", &[("B.cue", &sheet_x), ("X.bin", &x)]),
        ("B", &[("A.cue", &sheet_y), ("Y.bin", &y)]),
    ];
    update_games(&mut env, &games, false).await;

    // then
    assert_complete(
        &mut env,
        &[
            ("A.cue", &sheet_y),
            ("B.cue", &sheet_x),
            ("X.bin", &x),
            ("Y.bin", &y),
        ],
    )
    .await;
}

/// Each sheet must be rewritten to name the other track, at the place of the
/// other sheet.
#[tokio::test]
async fn sheets_and_tracks() {
    for is_reversed in [false, true] {
        // given
        let (x, y) = (
            synthetic_bytes(20 * 2352, 1, 1),
            synthetic_bytes(20 * 2352, 2, 1),
        );
        let mut env = library_of(&[
            (
                "A",
                &[("A.cue", &one_track_sheet("x", "A.bin")), ("A.bin", &x)],
            ),
            (
                "B",
                &[("B.cue", &one_track_sheet("y", "B.bin")), ("B.bin", &y)],
            ),
        ])
        .await;

        // when
        let (sheet_x, sheet_y) = (one_track_sheet("x", "B.bin"), one_track_sheet("y", "A.bin"));
        let games: [GameRoms<'_>; 2] = [
            ("A", &[("A.cue", &sheet_y), ("A.bin", &y)]),
            ("B", &[("B.cue", &sheet_x), ("B.bin", &x)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_complete(
            &mut env,
            &[
                ("A.bin", &y),
                ("A.cue", &sheet_y),
                ("B.bin", &x),
                ("B.cue", &sheet_x),
            ],
        )
        .await;
    }
}
