use super::*;
use crate::chd::{AsChd, ChdRomfile};
use crate::test_support::{
    SyntheticGdiSet, SyntheticGdiSpec, TestEnv, chd_sha1, create_cd_chd, dir_entry_names,
};

/// A library of two discs of a game, the first in a CHD, which is the parent of any made
/// of the second, still loose.
async fn first_disc_in_chd() -> (TestEnv, SyntheticGdiSet) {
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
    (env, set)
}

async fn read_chd(path: &Path) -> ChdRomfile {
    let romfile = CommonRomfile::from_path(&path).unwrap();
    romfile.as_chd().await.unwrap()
}

/// The second disc, loose or in a CHD that is a delta of the first's, is exported whole:
/// the first may not be exported with it.
#[tokio::test]
async fn test() {
    for is_delta in [false, true] {
        // given
        let (mut env, set) = first_disc_in_chd().await;
        let system = env.system().await;
        if is_delta {
            env.set_bool("CHD_PARENTS", true, system.id).await;
            env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();
            let directory = env.system_directory(&system).await;
            let chd = read_chd(&directory.join("Game (Disc 2).chd")).await;
            assert!(chd.parent_sha1.is_some());
        }
        let destination = new_destination(&env, "export");

        // when
        export_gdi_games(&mut env, &["CHD"], &destination).await;

        // then
        let names = ["Game (Disc 1).chd", "Game (Disc 2).chd"];
        assert_eq!(
            dir_entry_names(&destination),
            names.map(str::to_owned).into()
        );
        for (game, name) in set.games.iter().zip(names) {
            let path = destination.join(name);
            assert_eq!(read_chd(&path).await.parent_sha1, None);
            let expected = env.tmp_directory.join(name);
            create_cd_chd(&game.folder.join("disc.gdi"), &expected).await;
            assert_eq!(chd_sha1(&path).await, chd_sha1(&expected).await);
        }
    }
}

/// The tracks of a delta come out with the CHD of the first disc, not exported here.
#[tokio::test]
async fn test_delta_alone_to_original() {
    // given
    let (mut env, set) = first_disc_in_chd().await;
    let system = env.system().await;
    env.set_bool("CHD_PARENTS", true, system.id).await;
    env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();
    let destination = new_destination(&env, "export");

    // when
    let args = ["ORIGINAL", "--game-exact", "Game (Disc 2)"];
    export_gdi_games(&mut env, &args, &destination).await;

    // then
    assert_gdi_folder_without(&destination.join("Game (Disc 2)"), &set.games[1], &[]);
}

#[tokio::test]
async fn test_missing_parent() {
    // given
    let (mut env, _) = first_disc_in_chd().await;
    let system = env.system().await;
    env.set_bool("CHD_PARENTS", true, system.id).await;
    env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("Game (Disc 1).chd")).unwrap();
    for format in ["CHD", "ORIGINAL"] {
        // when
        let destination = new_destination(&env, format);
        let args = [format, "--game-exact", "Game (Disc 2)"];
        let output = export_gdi_games(&mut env, &args, &destination).await;

        // then
        assert!(
            output.contains("Failed to export \"Game (Disc 2)\": "),
            "{output}"
        );
        assert_eq!(dir_entry_names(&destination).len(), 0);
    }
}
