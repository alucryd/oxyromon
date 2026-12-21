use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two GDI games with the same audio track, and a CHD whose data tracks are neither's
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let folder = &set.games[0].folder;
    for name in ["track01.bin", "track03.bin"] {
        let path = folder.join(name);
        let size = path.metadata().unwrap().len();
        std::fs::write(&path, vec![0; size as usize]).unwrap();
    }
    let chd_path = gdi_chd(&env, &folder.join("disc.gdi"), "dump").await;

    // when
    env.run(&[
        "import-roms",
        "--trash",
        "-u",
        "skip",
        chd_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the audio track is skipped, so the CHD is left where it is rather than trashed
    assert!(chd_path.is_file());
    assert!(env.romfiles().await.is_empty());
}
