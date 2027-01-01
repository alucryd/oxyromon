use super::*;
use crate::chd::AsChd;
use crate::test_support::{SyntheticGdiSpec, TestEnv, dir_entry_names};

/// The second disc of a game is exported whole, and not as a delta of the library's
/// CHD of the first, which is not exported.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: "Game (Disc 1)",
                seed: 1,
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: "Game (Disc 2)",
                // for its sheet to be another than the first's
                track_names: Some(["track1.bin", "track2.raw", "track3.bin"]),
                seed: 2,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&set.games[0].zip_path]).await;
    env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();
    env.import_roms(&[&set.games[1].zip_path]).await;
    // generate-playlists takes Redump's systems
    sqlx::query("UPDATE systems SET url = ?")
        .bind(crate::download_dats::REDUMP_SYSTEM_URL)
        .execute(&mut *env.connection)
        .await
        .unwrap();
    env.run(&["generate-playlists", "-a"]).await.unwrap();
    let games = find_games(&mut env.connection).await;
    let second = games.iter().find(|game| game.name == "Game (Disc 2)");
    let parent = find_parent_chd_romfile_by_game(&mut env.connection, second.unwrap()).await;
    assert!(parent.is_some());
    let destination = new_destination(&env, "export");

    // when
    export_gdi_games(&mut env, &["CHD"], &destination).await;

    // then
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["Game (Disc 2).chd".to_owned()])
    );
    let chd = CommonRomfile::from_path(&destination.join("Game (Disc 2).chd"))
        .unwrap()
        .as_chd()
        .await
        .unwrap();
    assert_eq!(chd.parent_sha1, None);
}
