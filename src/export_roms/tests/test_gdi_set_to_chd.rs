use super::*;
use crate::test_support::{chd_sha1, create_cd_chd, dir_entry_names};

#[tokio::test]
async fn test() {
    for format in ["ORIGINAL", "ZIP", "7Z", "CHD"] {
        // given
        let (mut env, set) = gdi_sets(format).await;
        let destination = new_destination(&env, "export");

        // when
        export_gdi_games(&mut env, &["CHD"], &destination).await;

        // then
        assert_eq!(
            dir_entry_names(&destination),
            ["Game A.chd", "Game B.chd"].map(str::to_owned).into()
        );
        for (game, name) in set.games.iter().zip(["Game A.chd", "Game B.chd"]) {
            // made from the sheet: a CUE/BIN's CHD of the same tracks is another
            let expected = env.tmp_directory.join(name);
            create_cd_chd(&game.folder.join("disc.gdi"), &expected).await;
            assert_eq!(
                chd_sha1(&destination.join(name)).await,
                chd_sha1(&expected).await
            );
        }
    }
}
