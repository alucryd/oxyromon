use super::*;
use crate::test_support::synthetic_bytes;

const SHEET: &[u8] =
    b"3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track03.bin 0\n";
const NAMES: [&str; 3] = ["track01.bin", "track02.raw", "track03.bin"];

/// The three tracks of a GDI set.
fn tracks(seed: u8) -> Vec<Vec<u8>> {
    (1..=3)
        .map(|track| synthetic_bytes(16 * 2352, seed, track))
        .collect()
}

/// The ROMs of a GDI set of these `tracks`. All sets have the same sheet.
fn gdi_set(tracks: &[Vec<u8>]) -> Vec<NamedFile<'_>> {
    let tracks = NAMES.into_iter().zip(tracks);
    std::iter::once(("disc.gdi", SHEET))
        .chain(tracks.map(|(name, data)| (name, data.as_slice())))
        .collect()
}

/// The files of `games`, each in its game's folder.
async fn assert_sets(env: &mut TestEnv, games: &[GameRoms<'_>]) {
    let files: Vec<(String, &[u8])> = games
        .iter()
        .flat_map(|(game, roms)| {
            roms.iter()
                .map(move |(name, data)| (format!("{game}/{name}"), *data))
        })
        .collect();
    let files: Vec<NamedFile<'_>> = files
        .iter()
        .map(|(name, data)| (name.as_str(), *data))
        .collect();
    assert_files(env, &files, &[]).await;
}

#[tokio::test]
async fn two_renamed_sets() {
    for is_reversed in [false, true] {
        // given
        let (x, y) = (tracks(1), tracks(2));
        let (x, y) = (gdi_set(&x), gdi_set(&y));
        let mut env = library_beside(&[("A", &x), ("B", &y)], &[]).await;

        // when
        let games: [GameRoms<'_>; 2] = [("C", &x), ("D", &y)];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["C", "D"]);
        assert_sets(&mut env, &games).await;
    }
}

/// The set without files has the name closest to the old one, new or not.
#[tokio::test]
async fn one_renamed_set_beside_one_without_files() {
    for is_listed_before in [false, true] {
        for is_reversed in [false, true] {
            // given
            let (x, y) = (tracks(1), tracks(2));
            let (x, y) = (gdi_set(&x), gdi_set(&y));
            let other: GameRoms<'_> = ("Title 2", &y);
            let others = if is_listed_before {
                std::slice::from_ref(&other)
            } else {
                &[]
            };
            let mut env = library_beside(&[("Title 1", &x)], others).await;

            // when
            let games: [GameRoms<'_>; 2] = [("Renamed", &x), other];
            update_games(&mut env, &games, is_reversed).await;

            // then
            assert_eq!(complete_games(&mut env).await, ["Renamed"]);
            assert_sets(&mut env, &games[..1]).await;
        }
    }
}
