use super::*;
use crate::test_support::{create_cd_chd, synthetic_bytes};

#[tokio::test]
async fn test() {
    for is_reversed in [false, true] {
        // given two discs, each a loose cue sheet and a CHD
        let (x, y) = (
            synthetic_bytes(300 * 2352, 1, 1),
            synthetic_bytes(300 * 2352, 2, 1),
        );
        let mut env = TestEnv::new().await;
        let discs = [
            ("A", "A.cue", "A.bin", one_track_sheet("x", "A.bin"), &x),
            ("B", "B.cue", "B.bin", one_track_sheet("y", "B.bin"), &y),
        ];
        let roms = discs.each_ref().map(|(_, cue, bin, sheet, track)| {
            [(*cue, sheet.as_slice()), (*bin, track.as_slice())]
        });
        let games: [GameRoms<'_>; 2] = [("A", &roms[0]), ("B", &roms[1])];
        env.import_games_dat("Test System", "20260101", &games)
            .await;
        let mut chds = vec![];
        for (name, cue, bin, sheet, track) in &discs {
            let directory = env.sibling_directory(name);
            let cue = directory.join(cue);
            std::fs::write(&cue, sheet).unwrap();
            std::fs::write(directory.join(bin), track).unwrap();
            let chd = directory.join(format!("{name}.chd"));
            create_cd_chd(&cue, &chd).await;
            chds.push(std::fs::read(&chd).unwrap());
            env.import_roms(&[&cue, &chd]).await;
        }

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
                ("A.chd", &chds[1]),
                ("A.cue", &sheet_y),
                ("B.chd", &chds[0]),
                ("B.cue", &sheet_x),
            ],
        )
        .await;
    }
}
