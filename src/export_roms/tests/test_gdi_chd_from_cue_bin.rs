use super::*;
use crate::test_support::{TestEnv, dir_entry_names, rom_hashes};

/// A CHD made from a CUE/BIN, where chd-rs moves the pregaps, gives the set's tracks
/// too, and is exported to `CHD` as it is.
#[tokio::test]
async fn test() {
    // given
    let (mut env, staging) = TestEnv::with_gdi_game_in_cue_bin_chd().await;
    let tracks = ["track01.bin", "track02.bin", "track03.bin"];
    let hashes =
        |folder: &Path| tracks.map(|name| rom_hashes(&std::fs::read(folder.join(name)).unwrap()));

    for format in ["GDI", "ORIGINAL"] {
        // when
        let destination = new_destination(&env, format);
        export_gdi_games(&mut env, &[format], &destination).await;

        // then
        let folder = destination.join("Game");
        let mut names = dir_entry_names(&folder);
        assert!(names.remove("disc.gdi"));
        assert_eq!(names, tracks.map(str::to_owned).into());
        assert_eq!(hashes(&folder), hashes(&staging));
    }

    // when
    let destination = new_destination(&env, "CHD");
    export_gdi_games(&mut env, &["CHD"], &destination).await;

    // then
    let romfiles = env.romfiles().await;
    let romfile = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("chd"));
    let chd = std::fs::read(env.romfile_path(romfile.unwrap())).unwrap();
    assert!(std::fs::read(destination.join("Game.chd")).unwrap() == chd);
}
