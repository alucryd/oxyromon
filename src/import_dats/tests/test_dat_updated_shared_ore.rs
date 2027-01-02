use super::*;
use crate::test_support::{synthetic_bytes, synthetic_cd, write_cd_ore};

/// A dropped game's loose copy of a track leaves its place, the only one there is, to a
/// renamed disc's ORE, which does not list all it holds: its sheet is not rewritten.
#[tokio::test]
async fn beside_a_spare_copy() {
    for is_reversed in [false, true] {
        // given
        let disc = synthetic_cd(["Disc 1.bin", "Disc 2.bin"], ["Disc.cue", "unused.cue"]);
        let names = [
            "Renamed 1.bin",
            "Renamed 2.bin",
            "Renamed.cue",
            "unused.cue",
        ];
        let renamed = renamed_cd(&disc, &names);
        let [disc, renamed] = [&disc, &renamed].map(|roms| -> Vec<NamedFile<'_>> {
            let roms = roms[..3].iter();
            roms.map(|(name, data)| (*name, data.as_slice())).collect()
        });
        let x = synthetic_bytes(300 * 2352, 2, 1);
        let spare: [NamedFile<'_>; 2] = [("A 1.bin", disc[0].1), ("A 2.bin", &x)];
        let mut env = library_beside(&[("A", &spare)], &[]).await;
        env.import_games_dat("Test System", "20250301", &[("A", &spare), ("Disc", &disc)])
            .await;
        let directory = env.sibling_directory("Disc");
        for (name, data) in &disc {
            std::fs::write(directory.join(name), data).unwrap();
        }
        let ore = directory.join("Disc.ore");
        write_cd_ore(&directory.join("Disc.cue"), &ore);
        let ore_data = std::fs::read(&ore).unwrap();
        env.import_roms(&[&ore]).await;
        assert_eq!(complete_games(&mut env).await, ["A", "Disc"]);

        // when
        let games: [GameRoms<'_>; 2] = [("Renamed", &renamed), ("Z", &[("z.bin", b"more")])];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_files(
            &mut env,
            &[
                ("Renamed.ore", &ore_data),
                ("Trash/A 1.bin", disc[0].1),
                ("Trash/A 2.bin", &x),
            ],
            &[],
        )
        .await;
    }
}
