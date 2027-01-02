use super::*;
use crate::test_support::synthetic_bytes;

/// The update renames the track and keeps the cue sheet's name: the sheet to
/// rewrite is itself what holds the rewritten one's place.
#[tokio::test]
async fn test() {
    for is_sheet_first in [false, true] {
        // given
        let track = synthetic_bytes(20 * 2352, 1, 1);
        let sheet = one_track_sheet("Disc", "Old.bin");
        let mut env = library_of(&[("Disc", &[("Disc.cue", &sheet), ("Old.bin", &track)])]).await;

        // when
        let rewritten = one_track_sheet("Disc", "New.bin");
        let mut roms: [NamedFile<'_>; 2] = [("New.bin", &track), ("Disc.cue", &rewritten)];
        if is_sheet_first {
            roms.reverse();
        }
        update_games(&mut env, &[("Disc", &roms)], false).await;

        // then
        assert_complete(&mut env, &roms).await;
    }
}
