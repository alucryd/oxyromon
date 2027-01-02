use super::*;
use crate::test_support::{create_cd_chd, synthetic_bytes};

/// Two deltas of one parent trade names. The one that waits in the trash, away
/// from its parent, cannot be read there: it stays, and the update goes on.
#[tokio::test]
async fn test() {
    for is_reversed in [false, true] {
        // given
        let a = synthetic_bytes(300 * 2352, 1, 1);
        let (mut b, mut c) = (a.clone(), a.clone());
        b[1000] ^= 1;
        c[2000] ^= 1;
        let mut env = TestEnv::new().await;
        let games: [GameRoms<'_>; 3] = [
            ("A", &[("A.bin", &a)]),
            ("B", &[("B.bin", &b)]),
            ("C", &[("C.bin", &c)]),
        ];
        env.import_games_dat("Test System", "20260101", &games)
            .await;
        let directory = env.sibling_directory("staging");
        let parent = directory.join("A.chd");
        for (name, roms) in games {
            let sheet = directory.join(format!("{name}.cue"));
            let track = format!("{name}.bin");
            std::fs::write(&sheet, one_track_sheet(name, &track)).unwrap();
            std::fs::write(directory.join(track), roms[0].1).unwrap();
            if name == "A" {
                create_cd_chd(&sheet, &parent).await;
            } else {
                chd_rs::create_cd(
                    &sheet,
                    &directory.join(format!("{name}.chd")),
                    8 * chd_rs::CD_FRAME_SIZE,
                    [u32::from_be_bytes(*b"cdzl"), 0, 0, 0],
                    Some(&mut chd_rs::Chd::open(&parent).unwrap()),
                    &mut |_| {},
                )
                .unwrap();
            }
        }
        // a delta is read beside its parent, which goes last
        let chds = ["B.chd", "C.chd", "A.chd"].map(|name| directory.join(name));
        let [chd_b, chd_c, chd_a] = chds.each_ref().map(|chd| std::fs::read(chd).unwrap());
        env.import_roms(&chds.each_ref().map(PathBuf::as_path))
            .await;
        assert_eq!(env.romfiles().await.len(), 3);

        // when
        let games: [GameRoms<'_>; 3] = [
            ("A", &[("A.bin", &a)]),
            ("B", &[("B.bin", &c)]),
            ("C", &[("C.bin", &b)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then the first one moved is blocked, and the other one takes its place
        let (files, blocked): ([NamedFile<'_>; 3], &str) = if is_reversed {
            let blocked = ("Trash/C.chd", chd_c.as_slice());
            ([("A.chd", &chd_a), ("C.chd", &chd_b), blocked], "B")
        } else {
            let blocked = ("Trash/B.chd", chd_b.as_slice());
            ([("A.chd", &chd_a), ("B.chd", &chd_c), blocked], "C")
        };
        assert_files(&mut env, &files, &[]).await;
        for game in find_games(&mut env.connection).await {
            let completion = match game.name == blocked {
                true => Completion::None,
                false => Completion::Full,
            };
            assert_eq!(game.completion, completion as i64, "{}", game.name);
        }
    }
}
