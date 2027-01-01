use super::*;
use crate::test_support::{SyntheticGdiSpec, chd_sha1, create_cd_chd};

/// The GDI sheet is the one read when the game has a CUE sheet too.
#[tokio::test]
async fn test() {
    for format in ["ORIGINAL", "ZIP"] {
        // given
        let spec = SyntheticGdiSpec {
            other_files: &[("disc.cue", b"FILE")],
            ..Default::default()
        };
        let (mut env, set) = gdi_sets_with(format, spec).await;
        let destination = new_destination(&env, "export");

        // when
        for args in [["GDI"], ["CHD"]] {
            export_gdi_games(&mut env, &args, &destination).await;
        }

        // then
        let game = &set.games[0];
        assert_gdi_folder_without(&destination.join("Game A"), game, &["disc.cue"]);
        let expected = env.tmp_directory.join("expected.chd");
        create_cd_chd(&game.folder.join("disc.gdi"), &expected).await;
        assert_eq!(
            chd_sha1(&destination.join("Game A.chd")).await,
            chd_sha1(&expected).await
        );
    }
}
