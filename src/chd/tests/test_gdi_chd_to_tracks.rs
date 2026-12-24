use super::*;
use crate::test_support::rom_hashes;

/// The SHA-1 of each file, in order.
fn sha1s(paths: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    paths
        .into_iter()
        .map(|path| rom_hashes(&std::fs::read(path).unwrap()).3)
        .collect()
}

/// The SHA-1s of the tracks of `chd`, cut as a sheet of `sheet_extension` cuts them.
async fn extract(env: &TestEnv, chd: &ChdRomfile, sheet_extension: &str) -> Vec<String> {
    let extracted = env.tmp_directory.join(sheet_extension);
    std::fs::create_dir(&extracted).unwrap();
    let tracks = chd
        .to_tracks(&env.progress_bar, &extracted, sheet_extension)
        .await
        .unwrap();
    sha1s(tracks.into_iter().map(|track| track.path))
}

#[tokio::test]
async fn test_made_from_a_gdi() {
    for (data_ext, data_sector_size) in [("bin", 2352), ("iso", 2048)] {
        // given
        let env = TestEnv::new().await;
        let set = env.create_synthetic_gdi_set(
            "Test Dreamcast",
            &[SyntheticGdiSpec {
                game_name: "Game",
                data_ext,
                data_sector_size,
                seed: 11,
                ..Default::default()
            }],
        );
        let game = &set.games[0];
        let chd = gdi_chd(&env, &game.folder).await;

        // when, then each track is as it was, in the disc's order
        let names = [
            format!("track01.{data_ext}"),
            "track02.raw".to_owned(),
            format!("track03.{data_ext}"),
        ];
        assert_eq!(
            extract(&env, &chd, GDI_EXTENSION).await,
            names.map(|name| game.file_hashes[&name].1.clone()),
            "{data_ext}"
        );
    }
}

#[tokio::test]
async fn test_made_from_a_cue_bin() {
    // given a GD-ROM's CHD whose second track started with its pregap
    let (mut env, folder) = TestEnv::with_gdi_game_in_cue_bin_chd().await;
    let romfiles = env.romfiles().await;
    let chd = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with(".chd"));
    let chd = CommonRomfile::from_path(&env.romfile_path(chd.unwrap()))
        .unwrap()
        .as_chd()
        .await
        .unwrap();
    let tracks = sha1s(["track01.bin", "track02.bin", "track03.bin"].map(|name| folder.join(name)));

    // when, then only an extraction to CUE/BIN gives its tracks back
    assert_eq!(extract(&env, &chd, CUE_EXTENSION).await, tracks);
    assert_ne!(extract(&env, &chd, GDI_EXTENSION).await, tracks);
}
