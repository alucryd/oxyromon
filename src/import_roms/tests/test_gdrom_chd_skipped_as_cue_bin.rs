use super::*;
use crate::test_support::{RecordingTerm, TestEnv, logiqx_dat, synthetic_bytes};

const SHEET: &[u8] =
    b"3\n1 0 4 2048 track01.iso 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.iso 0\n";

/// Imports with `args` a GD-ROM CHD of "Game A", whose `shared_track` "Game B" has too, and
/// checks it is left where it is: track 3 is skipped as CUE/BIN already, track 1 as GDI only.
/// "Game A" lists the CHD's GDI tracks without a sheet or, with `other_track`, the sheet and
/// another track 2.
async fn assert_left_in_place(other_track: bool, shared_track: &str, args: &[&str]) {
    // given
    let mut env = TestEnv::new().await;
    // as in `gdi_only_set`: of the CUE/BIN tracks, only the third is one the DAT lists
    let track01 = synthetic_bytes(450 * 2048, 53, 1);
    let track02 = synthetic_bytes(16 * 2352, 53, 2);
    let track03 = synthetic_bytes(16 * 2048, 53, 3);
    let track02_of_game = synthetic_bytes(16 * 2352, 54, 2);
    let gdi_dir = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&gdi_dir).unwrap();
    for (name, bytes) in [
        ("disc.gdi", SHEET),
        ("track01.iso", &track01),
        ("track02.raw", &track02),
        ("track03.iso", &track03),
    ] {
        std::fs::write(gdi_dir.join(name), bytes).unwrap();
    }
    let mut roms: Vec<(&str, &[u8])> = vec![("track01.iso", &track01), ("track03.iso", &track03)];
    if other_track {
        roms.extend([("disc.gdi", SHEET), ("track02.raw", &track02_of_game)]);
    } else {
        roms.push(("track02.raw", &track02));
    }
    let shared_rom = *roms.iter().find(|(name, _)| *name == shared_track).unwrap();
    let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
    std::fs::write(
        &dat_path,
        logiqx_dat(
            "Sega - Dreamcast",
            &[("Game A", roms.as_slice()), ("Game B", &[shared_rom])],
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let chd_path = gdi_chd(&env, &gdi_dir.join("disc.gdi"), "dump").await;

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let mut argv = vec!["import-roms", "-u", "skip"];
    argv.extend(args);
    argv.push(chd_path.to_str().unwrap());
    env.run(&argv).await.unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("Multiple matches, skipping"), "{output}");
    assert!(!output.contains("CRC mismatch"), "{output}");
    assert!(chd_path.is_file(), "{output}");
    assert!(env.romfiles().await.is_empty());
}

#[tokio::test]
async fn test_game_without_sheet() {
    assert_left_in_place(false, "track03.iso", &[]).await;
}

#[tokio::test]
async fn test_game_without_sheet_trash() {
    assert_left_in_place(false, "track03.iso", &["-t"]).await;
}

#[tokio::test]
async fn test_game_without_sheet_delete() {
    assert_left_in_place(false, "track03.iso", &["-d"]).await;
}

#[tokio::test]
async fn test_other_track() {
    assert_left_in_place(true, "track03.iso", &[]).await;
}

#[tokio::test]
async fn test_other_track_trash() {
    assert_left_in_place(true, "track03.iso", &["-t"]).await;
}

#[tokio::test]
async fn test_other_track_delete() {
    assert_left_in_place(true, "track03.iso", &["-d"]).await;
}

#[tokio::test]
async fn test_skipped_as_gdi_only() {
    assert_left_in_place(true, "track01.iso", &[]).await;
}

#[tokio::test]
async fn test_skipped_as_gdi_only_trash() {
    assert_left_in_place(true, "track01.iso", &["-t"]).await;
}

#[tokio::test]
async fn test_skipped_as_gdi_only_delete() {
    assert_left_in_place(true, "track01.iso", &["-d"]).await;
}
