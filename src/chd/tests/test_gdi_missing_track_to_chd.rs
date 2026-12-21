use super::*;
use crate::test_support::TestEnv;

/// Makes a CHD of a GDI set once `break_set` has changed its folder, and
/// checks it fails naming `track`, writing nothing.
async fn assert_fails(break_set: impl FnOnce(&Path), track: &str) {
    let env = TestEnv::new().await;
    let folder = gdi_set(&env);
    let gdi = load_gdi(&folder, "disc.gdi");
    let out_dir = env.tmp_directory.join("out");
    std::fs::create_dir(&out_dir).unwrap();
    break_set(&folder);

    let Err(error) = gdi
        .to_chd_named(&env.progress_bar, &out_dir, "Game", &[], &None, None)
        .await
    else {
        panic!("a CHD was made without {track}");
    };

    assert!(format!("{error:#}").contains(track), "{error:#}");
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn test_last_track() {
    assert_fails(
        |folder| std::fs::remove_file(folder.join("track03.bin")).unwrap(),
        "track03.bin",
    )
    .await;
}

#[tokio::test]
async fn test_middle_track() {
    assert_fails(
        |folder| std::fs::remove_file(folder.join("track02.raw")).unwrap(),
        "track02.raw",
    )
    .await;
}

#[tokio::test]
async fn test_sheet_beside_other_tracks() {
    // given a sheet away from its tracks, beside another set's files of the same names
    let env = TestEnv::new().await;
    let folder = gdi_set(&env);
    let mut gdi = load_gdi(&folder, "disc.gdi");
    let other = env.tmp_directory.join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::copy(folder.join("disc.gdi"), other.join("disc.gdi")).unwrap();
    for track_romfile in &gdi.track_romfiles {
        let name = track_romfile.path.file_name().unwrap();
        std::fs::write(other.join(name), vec![0; 16 * 2352]).unwrap();
    }
    gdi.gdi_romfile = CommonRomfile::from_path(&other.join("disc.gdi")).unwrap();
    let out_dir = env.tmp_directory.join("out");
    std::fs::create_dir(&out_dir).unwrap();

    // when
    let result = gdi
        .to_chd_named(&env.progress_bar, &out_dir, "Game", &[], &None, None)
        .await;

    // then no CHD is made of the other set's tracks
    assert!(result.is_err());
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn test_sheet_listing_another_track() {
    // given a set without the last track its sheet lists
    let env = TestEnv::new().await;
    let mut gdi = load_gdi(&gdi_set(&env), "disc.gdi");
    gdi.track_romfiles.pop();
    let out_dir = env.tmp_directory.join("out");
    std::fs::create_dir(&out_dir).unwrap();

    // when
    let result = gdi
        .to_chd_named(&env.progress_bar, &out_dir, "Game", &[], &None, None)
        .await;

    // then no CHD is made with a track the set doesn't have
    let error = result.err().unwrap();
    assert!(
        format!("{error:#}").contains("lists 3 tracks, not 2"),
        "{error:#}"
    );
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0);
}
