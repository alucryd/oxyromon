use super::*;
use crate::test_support::{create_cd_chd, synthetic_bytes};

/// A cue sheet of two audio `tracks`.
fn two_track_sheet(tracks: [&str; 2]) -> Vec<u8> {
    let entry = |(number, track): (usize, &str)| {
        format!("FILE \"{track}\" BINARY\n  TRACK 0{number} AUDIO\n    INDEX 01 00:00:00\n")
    };
    (1..)
        .zip(tracks)
        .map(entry)
        .collect::<String>()
        .into_bytes()
}

/// Imports the cue sheet and the CHD of the disc `name`, of these `roms`, and returns the
/// CHD's bytes.
async fn import_disc(env: &mut TestEnv, name: &str, roms: &[NamedFile<'_>]) -> Vec<u8> {
    let directory = env.sibling_directory(name);
    for (name, data) in roms {
        std::fs::write(directory.join(name), data).unwrap();
    }
    let sheet = directory.join(format!("{name}.cue"));
    let chd = directory.join(format!("{name}.chd"));
    create_cd_chd(&sheet, &chd).await;
    let data = std::fs::read(&chd).unwrap();
    env.import_roms(&[&sheet, &chd]).await;
    data
}

/// A disc's CHD, whose first track another game lists too, goes to its renamed game. A
/// dropped game's loose copy of that track, moved first, leaves it its place.
#[tokio::test]
async fn beside_a_spare_copy() {
    for is_reversed in [false, true] {
        // given
        let [s, x, y, z] = [1, 2, 3, 4].map(|seed| synthetic_bytes(300 * 2352, seed, 1));
        let sheet = two_track_sheet(["Disc 1.bin", "Disc 2.bin"]);
        let disc = [
            ("Disc.cue", &*sheet),
            ("Disc 1.bin", &*s),
            ("Disc 2.bin", &*x),
        ];
        let mut env = library_beside(&[("A", &[("A 1.bin", &s), ("A 2.bin", &y)])], &[]).await;
        env.import_games_dat(
            "Test System",
            "20250301",
            &[("A", &[("A 1.bin", &s), ("A 2.bin", &y)]), ("Disc", &disc)],
        )
        .await;
        let chd = import_disc(&mut env, "Disc", &disc).await;
        assert_eq!(complete_games(&mut env).await, ["A", "Disc"]);

        // when
        let renamed_sheet = two_track_sheet(["Renamed 1.bin", "Renamed 2.bin"]);
        let games: [GameRoms<'_>; 2] = [
            (
                "Renamed",
                &[
                    ("Renamed.cue", &renamed_sheet),
                    ("Renamed 1.bin", &s),
                    ("Renamed 2.bin", &x),
                ],
            ),
            ("A 2", &[("A 2 1.bin", &s), ("A 2 2.bin", &z)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["Renamed"]);
        assert_files(
            &mut env,
            &[
                ("A 2 1.bin", &s),
                ("Renamed.chd", &chd),
                ("Renamed.cue", &renamed_sheet),
                ("Trash/A 2.bin", &y),
            ],
            &[],
        )
        .await;
    }
}

/// The CHDs hold the discs' tracks alone, and the sheets do not change: each CHD goes to the
/// game that lists its tracks, not the one that has most of its old game's ROMs.
#[tokio::test]
async fn traded_tracks() {
    for is_reversed in [false, true] {
        // given
        let [s, x, y] = [1, 2, 3].map(|seed| synthetic_bytes(300 * 2352, seed, 1));
        let sheets = ["A", "B"]
            .map(|name| two_track_sheet([&format!("{name} 1.bin"), &format!("{name} 2.bin")]));
        let roms_a = |track| [("A.cue", &*sheets[0]), ("A 1.bin", &*s), ("A 2.bin", track)];
        let roms_b = |track| [("B.cue", &*sheets[1]), ("B 1.bin", &*s), ("B 2.bin", track)];
        let (a, b) = (roms_a(&x), roms_b(&y));
        let games: [GameRoms<'_>; 2] = [("A", &a), ("B", &b)];
        let mut env = TestEnv::new().await;
        let mut chds = vec![];
        for (index, (name, roms)) in games.iter().enumerate() {
            env.import_games_dat("Test System", &format!("2025010{index}"), &games[..=index])
                .await;
            chds.push(import_disc(&mut env, name, roms).await);
        }

        // when
        let (a, b) = (roms_a(&y), roms_b(&x));
        update_games(&mut env, &[("A", &a), ("B", &b)], is_reversed).await;

        // then
        assert_complete(
            &mut env,
            &[
                ("A.chd", &chds[1]),
                ("A.cue", &sheets[0]),
                ("B.chd", &chds[0]),
                ("B.cue", &sheets[1]),
            ],
        )
        .await;
    }
}

/// Imports the disc `games`, the second as a delta CHD of the first one's, and returns the CHDs'
/// bytes.
async fn import_delta(env: &mut TestEnv, games: &[GameRoms<'_>; 2]) -> [Vec<u8>; 2] {
    let directory = env.sibling_directory("staging");
    for (name, roms) in games {
        let mut sheet = String::new();
        for (number, (track, data)) in (1..).zip(*roms) {
            sheet += &format!(
                "FILE \"{track}\" BINARY\n  TRACK 0{number} AUDIO\n    INDEX 01 00:00:00\n"
            );
            std::fs::write(directory.join(track), data).unwrap();
        }
        std::fs::write(directory.join(format!("{name}.cue")), sheet).unwrap();
    }
    let [parent, delta] = games.map(|(name, _)| directory.join(format!("{name}.chd")));
    create_cd_chd(&parent.with_extension("cue"), &parent).await;
    chd_rs::create_cd(
        &delta.with_extension("cue"),
        &delta,
        8 * chd_rs::CD_FRAME_SIZE,
        [u32::from_be_bytes(*b"cdzl"), 0, 0, 0],
        Some(&mut chd_rs::Chd::open(&parent).unwrap()),
        &mut |_| {},
    )
    .unwrap();
    let chds = [&parent, &delta].map(|chd| std::fs::read(chd).unwrap());
    // a delta is read beside its parent, which goes last
    for chd in [&delta, &parent] {
        env.run(&["import-roms", "-u", "first", chd.to_str().unwrap()])
            .await
            .unwrap();
    }
    chds
}

/// A delta shares a track with its parent, beside which alone it can be read: it cannot wait
/// in the trash.
#[tokio::test]
async fn delta_and_its_parent() {
    for is_reversed in [false, true] {
        // given
        let [s, x] = [1, 2].map(|seed| synthetic_bytes(300 * 2352, seed, 1));
        let mut y = x.clone();
        y[1000] ^= 1;
        let mut env = TestEnv::new().await;
        let games: [GameRoms<'_>; 2] = [
            ("A", &[("A 1.bin", &s), ("A 2.bin", &x)]),
            ("B", &[("B 1.bin", &s), ("B 2.bin", &y)]),
        ];
        env.import_games_dat("Test System", "20250101", &games)
            .await;
        let chds = import_delta(&mut env, &games).await;
        assert_eq!(complete_games(&mut env).await, ["A", "B"]);

        // when
        let games: [GameRoms<'_>; 2] = [
            ("C", &[("C 1.bin", &s), ("C 2.bin", &x)]),
            ("D", &[("D 1.bin", &s), ("D 2.bin", &y)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_complete(&mut env, &[("C.chd", &chds[0]), ("D.chd", &chds[1])]).await;
    }
}

/// A delta's parent holds one track, which a dropped game has a loose copy of: the parent does
/// not wait in the trash, where the delta could not be read beside it.
#[tokio::test]
async fn delta_and_its_parent_beside_a_spare_copy() {
    for is_reversed in [false, true] {
        // given
        let x = synthetic_bytes(300 * 2352, 1, 1);
        let mut y = x.clone();
        y[1000] ^= 1;
        let copy: GameRoms<'_> = ("Copy", &[("copy.bin", &x)]);
        let mut env = library_beside(&[copy], &[]).await;
        let games: [GameRoms<'_>; 2] = [("A", &[("A.bin", &x)]), ("B", &[("B.bin", &y)])];
        env.import_games_dat("Test System", "20250301", &[copy, games[0], games[1]])
            .await;
        let chds = import_delta(&mut env, &games).await;
        assert_eq!(complete_games(&mut env).await, ["A", "B", "Copy"]);

        // when
        let games: [GameRoms<'_>; 2] = [("C", &[("C.bin", &x)]), ("D", &[("D.bin", &y)])];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["C", "D"]);
        assert_files(
            &mut env,
            &[
                ("C.chd", &chds[0]),
                ("D.chd", &chds[1]),
                ("Trash/copy.bin", &x),
            ],
            &[],
        )
        .await;
    }
}

/// The parent's game is dropped, another game listing one of its tracks: the delta is read
/// before its parent goes to the trash.
#[tokio::test]
async fn delta_of_a_dropped_parent() {
    for is_reversed in [false, true] {
        // given
        let [s, x] = [1, 2].map(|seed| synthetic_bytes(300 * 2352, seed, 1));
        let mut y = x.clone();
        y[1000] ^= 1;
        let mut env = TestEnv::new().await;
        let games: [GameRoms<'_>; 2] = [
            ("B", &[("B 1.bin", &x), ("B 2.bin", &s)]),
            ("A", &[("A.bin", &y)]),
        ];
        env.import_games_dat("Test System", "20250101", &games)
            .await;
        let chds = import_delta(&mut env, &games).await;
        assert_eq!(complete_games(&mut env).await, ["A", "B"]);

        // when
        let games: [GameRoms<'_>; 2] = [
            ("C", &[("C.bin", &y)]),
            ("D", &[("D 1.bin", &s), ("D 2.bin", b"more")]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["C"]);
        assert_files(
            &mut env,
            &[("C.chd", &chds[1]), ("Trash/B.chd", &chds[0])],
            &[],
        )
        .await;
    }
}
