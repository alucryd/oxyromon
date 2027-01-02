use super::*;
use crate::test_support::{synthetic_bytes, synthetic_cd, write_cd_ore};

/// Updates a library of the games "A" and "B", of the ROMs `old`, to a DAT that
/// lists `new`, in both orders. Each game is an ORE that `write_ore` writes of
/// its last ROM's file.
async fn assert_trade(
    old: [&[NamedFile<'_>]; 2],
    new: [&[NamedFile<'_>]; 2],
    write_ore: fn(&Path, &Path),
) {
    for is_reversed in [false, true] {
        // given
        let mut env = TestEnv::new().await;
        env.import_games_dat("Test System", "20260101", &[("A", old[0]), ("B", old[1])])
            .await;
        let mut ores = vec![];
        for (name, roms) in [("A", old[0]), ("B", old[1])] {
            let directory = env.sibling_directory(name);
            for (name, data) in roms {
                std::fs::write(directory.join(name), data).unwrap();
            }
            let ore = directory.join(format!("{name}.ore"));
            write_ore(&directory.join(roms.last().unwrap().0), &ore);
            ores.push(std::fs::read(&ore).unwrap());
            env.import_roms(&[&ore]).await;
        }

        // when
        update_games(&mut env, &[("A", new[0]), ("B", new[1])], is_reversed).await;

        // then
        assert_complete(&mut env, &[("A.ore", &ores[1]), ("B.ore", &ores[0])]).await;
    }
}

#[tokio::test]
async fn floppy_disks() {
    let (x, y) = (
        synthetic_bytes(880 * 1024, 1, 1),
        synthetic_bytes(880 * 1024, 2, 1),
    );
    assert_trade(
        [&[("A.adf", &x)], &[("B.adf", &y)]],
        [&[("A.adf", &y)], &[("B.adf", &x)]],
        |disk, ore| {
            let options = ore_rs::Options {
                platform: Some("amiga"),
                ..ore_rs::Options::default()
            };
            ore_rs::compress(disk, ore, &options, &[], &mut |_| {}).unwrap();
        },
    )
    .await;
}

/// The games alone trade names, as an ORE's sheet is not rewritten.
#[tokio::test]
async fn cds() {
    let cd_a = synthetic_cd(["A1.bin", "A2.bin"], ["A.cue", "unused.cue"]);
    let mut cd_b = synthetic_cd(["B1.bin", "B2.bin"], ["B.cue", "unused.cue"]);
    for (salt, (_, track)) in (1..).zip(&mut cd_b[..2]) {
        *track = synthetic_bytes(track.len(), 2, salt);
    }
    let [a, b] = [&cd_a, &cd_b].map(|cd| -> Vec<NamedFile<'_>> {
        let roms = cd[..3].iter();
        roms.map(|(name, data)| (*name, data.as_slice())).collect()
    });
    assert_trade([&a, &b], [&b, &a], write_cd_ore).await;
}
