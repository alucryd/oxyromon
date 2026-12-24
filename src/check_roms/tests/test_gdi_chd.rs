use crate::test_support::{SyntheticGdiSpec, TestEnv, create_cd_chd};

/// Imports the sheet and the CHD of a GDI game of tracks `track_names`, the data
/// ones of `data_sector_size` bytes a sector, and checks it, the CHD replaced by
/// one with `altered`'s first bytes overwritten. Returns whether its sheet and
/// its CHD are trashed.
async fn check(
    track_names: [&str; 3],
    data_sector_size: u16,
    altered: Option<&str>,
) -> (bool, bool) {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Game (USA)",
            data_sector_size,
            track_names: Some(track_names),
            seed: 74,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let game = &set.games[0];
    let gdi_path = game.folder.join("disc.gdi");
    let chd_path = env.tmp_directory.join("Game (USA).chd");
    create_cd_chd(&gdi_path, &chd_path).await;
    env.import_roms(&[&gdi_path, &chd_path]).await;
    let system = env.system().await;
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 4);
    if let Some(altered) = altered {
        std::fs::write(&gdi_path, &game.gdi_content).unwrap();
        env.corrupt(&game.folder.join(altered)).await;
        let romfiles = env.romfiles().await;
        let chd = romfiles.iter().find(|rf| rf.path.ends_with(".chd"));
        create_cd_chd(&gdi_path, &env.romfile_path(chd.unwrap())).await;
    }

    env.run(&["check-roms", "-a"]).await.unwrap();

    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let is_trashed = |extension: &str| {
        let romfile = romfiles.iter().find(|rf| rf.path.ends_with(extension));
        romfile.unwrap().path.contains("/Trash/")
    };
    (is_trashed(".gdi"), is_trashed(".chd"))
}

#[tokio::test]
async fn test_right_tracks() {
    for (track_names, data_sector_size) in [
        (["track01.bin", "track02.raw", "track03.bin"], 2352),
        (["track01.iso", "track02.raw", "track03.iso"], 2048),
        // in another order than their names
        (["low.iso", "audio.raw", "high.iso"], 2048),
    ] {
        assert_eq!(
            check(track_names, data_sector_size, None).await,
            (false, false),
            "{track_names:?}"
        );
    }
}

#[tokio::test]
async fn test_altered_track() {
    let track_names = ["low.iso", "audio.raw", "high.iso"];
    for altered in track_names {
        assert_eq!(
            check(track_names, 2048, Some(altered)).await,
            (false, true),
            "{altered}"
        );
    }
}
