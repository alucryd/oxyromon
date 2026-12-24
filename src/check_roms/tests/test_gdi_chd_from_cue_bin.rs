use crate::test_support::{TestEnv, create_cd_chd};

/// Checks a game whose DAT lists a GDI sheet, its CHD made from its CUE/BIN, with
/// `altered`'s first bytes overwritten. Returns the files trashed.
async fn trashed(altered: Option<&str>) -> Vec<String> {
    let (mut env, folder) = TestEnv::with_gdi_game_in_cue_bin_chd().await;
    if let Some(altered) = altered {
        env.corrupt(&folder.join(altered)).await;
        let romfiles = env.romfiles().await;
        let chd = romfiles.iter().find(|rf| rf.path.ends_with(".chd"));
        create_cd_chd(&folder.join("disc.cue"), &env.romfile_path(chd.unwrap())).await;
    }

    env.run(&["check-roms", "-a"]).await.unwrap();

    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    romfiles
        .into_iter()
        .filter(|rf| rf.path.contains("/Trash/"))
        .map(|rf| rf.path.rsplit('/').next().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn test_right_tracks() {
    assert!(trashed(None).await.is_empty());
}

#[tokio::test]
async fn test_altered_track() {
    for altered in ["track01.bin", "track02.bin", "track03.bin"] {
        assert_eq!(trashed(Some(altered)).await, ["Game.chd"], "{altered}");
    }
}
