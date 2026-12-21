use super::*;
use crate::test_support::{TestEnv, dir_entry_names};
use std::collections::HashSet;

/// A GDI set's CHD, and the ROMs of its tracks, in order.
async fn gdi_chd(env: &TestEnv) -> (ChdRomfile, Vec<Rom>) {
    let gdi = load_gdi(&gdi_set(env), "disc.gdi");
    let chd = gdi
        .to_chd_named(
            &env.progress_bar,
            &env.tmp_directory,
            "Game",
            &[],
            &None,
            None,
        )
        .await
        .unwrap();
    let roms = gdi
        .track_romfiles
        .iter()
        .map(|track_romfile| Rom {
            id: 1,
            name: track_romfile
                .path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned(),
            bios: false,
            disk: false,
            size: 0,
            crc: None,
            md5: None,
            sha1: None,
            rom_status: None,
            game_id: 1,
            romfile_id: None,
            parent_id: None,
            original: true,
        })
        .collect();
    (chd, roms)
}

#[tokio::test]
async fn test_track_that_cannot_be_renamed() {
    // given a folder where the second track would go
    let env = TestEnv::new().await;
    let (chd, roms) = gdi_chd(&env).await;
    let extracted = env.tmp_directory.join("extracted");
    std::fs::create_dir_all(extracted.join("track02.raw").join("taken")).unwrap();

    // when
    let result = chd
        .to_gdi(
            &env.progress_bar,
            &extracted,
            None,
            &roms.iter().collect::<Vec<&Rom>>(),
            true,
        )
        .await;

    // then none of the set is left beside it
    assert!(result.is_err());
    assert_eq!(
        dir_entry_names(&extracted),
        HashSet::from(["track02.raw".to_owned()])
    );
}

#[tokio::test]
async fn test_other_number_of_tracks() {
    // given fewer ROMs than the CHD has tracks
    let env = TestEnv::new().await;
    let (chd, roms) = gdi_chd(&env).await;
    let extracted = env.tmp_directory.join("extracted");
    std::fs::create_dir(&extracted).unwrap();

    // when
    let result = chd
        .to_gdi(
            &env.progress_bar,
            &extracted,
            None,
            &roms.iter().take(2).collect::<Vec<&Rom>>(),
            true,
        )
        .await;

    // then
    let Err(error) = result else {
        panic!("a CHD of 3 tracks was taken for one of 2");
    };
    assert!(
        error.to_string().contains("CHD track count mismatch"),
        "{error:#}"
    );
    assert!(dir_entry_names(&extracted).is_empty());
}
