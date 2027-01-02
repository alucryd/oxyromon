use super::*;
use crate::test_support::synthetic_bytes;

const NAMES: [&str; 4] = ["disc.gdi", "track01.bin", "track02.raw", "track03.bin"];

/// The files of a GDI set, in the order of [`NAMES`]. No two sets share one.
fn gdi_set(seed: u8) -> Vec<Vec<u8>> {
    let sheet = format!(
        "3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track03.bin 0\n{}",
        "\n".repeat(seed.into())
    );
    let mut files = vec![sheet.into_bytes()];
    files.extend((1..=3).map(|track| synthetic_bytes(16 * 2352, seed, track)));
    files
}

/// Updates a library of `sets`, each loose in its game's folder, to a DAT that
/// gives each game's name to the set before it, in both orders. All the files of
/// one name meet in the trash.
async fn assert_trade<const N: usize>(names: [&str; N]) {
    for is_reversed in [false, true] {
        // given
        let sets: Vec<Vec<Vec<u8>>> = (1..).take(N).map(gdi_set).collect();
        let roms: Vec<Vec<NamedFile<'_>>> = sets
            .iter()
            .map(|set| {
                let files = NAMES.iter().zip(set);
                files.map(|(name, data)| (*name, data.as_slice())).collect()
            })
            .collect();
        let named = |offset: usize| -> Vec<GameRoms<'_>> {
            let games = names.iter().enumerate();
            games
                .map(|(index, name)| (*name, roms[(index + offset) % N].as_slice()))
                .collect()
        };
        let mut env = library_of(&named(0)).await;

        // when
        let games = named(N - 1);
        update_games(&mut env, &games, is_reversed).await;

        // then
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
        assert_complete(&mut env, &files).await;
    }
}

#[tokio::test]
async fn two_sets() {
    assert_trade(["A", "B"]).await;
}

#[tokio::test]
async fn cycle_of_three() {
    assert_trade(["A", "B", "C"]).await;
}
