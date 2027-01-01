use super::*;
use crate::test_support::dir_entry_names;

#[tokio::test]
async fn test() {
    for format in ["ORIGINAL", "ZIP", "7Z", "CHD"] {
        // given
        let (mut env, set) = gdi_sets(format).await;
        let destination = new_destination(&env, "export");

        // when
        export_gdi_games(&mut env, &["GDI"], &destination).await;

        // then
        assert_eq!(
            dir_entry_names(&destination),
            ["Game A", "Game B"].map(str::to_owned).into()
        );
        assert_gdi_folder_without(&destination.join("Game A"), &set.games[0], &[]);
        assert_gdi_folder_without(&destination.join("Game B"), &set.games[1], &["IP.BIN"]);
    }
}
