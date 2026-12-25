use super::*;
use crate::test_support::{dir_entry_names, synthetic_bytes};
use std::collections::HashSet;

/// The paths told before an extraction are those it writes to.
async fn assert_extracted(tracks: usize, names: &[&str]) {
    // given
    let env = TestEnv::new().await;
    let sheet_path = env.tmp_directory.join("disc.cue");
    let mut sheet = String::new();
    for number in 1..=tracks {
        let name = format!("{number}.bin");
        let data = synthetic_bytes(64 * 2352, number as u8, 0);
        std::fs::write(env.tmp_directory.join(&name), data).unwrap();
        sheet += &format!(
            "FILE \"{name}\" BINARY\n  TRACK {number:02} MODE1/2352\n    INDEX 01 00:00:00\n"
        );
    }
    std::fs::write(&sheet_path, sheet).unwrap();
    let chd_path = env.tmp_directory.join("Game v1.0.chd");
    create_cd_chd(&sheet_path, &chd_path).await;
    let chd_romfile = CommonRomfile::from_path(&chd_path)
        .unwrap()
        .as_chd()
        .await
        .unwrap();
    let directory = env.tmp_directory.join("extracted");
    std::fs::create_dir(&directory).unwrap();

    // when
    let paths = chd_romfile.extracted_track_paths(&directory);
    extract_chd(
        &env.progress_bar,
        &chd_path,
        &directory,
        BIN_EXTENSION,
        Some(CUE_EXTENSION),
        &chd_romfile.chd_type,
        &None,
        tracks > 1,
    )
    .await
    .unwrap();

    // then
    let expected: Vec<PathBuf> = names.iter().map(|name| directory.join(name)).collect();
    assert_eq!(paths, expected);
    let mut files: HashSet<String> = names.iter().map(|&name| name.to_owned()).collect();
    files.insert(".Game v1.0.cue".to_owned());
    assert_eq!(dir_entry_names(&directory), files);
}

#[tokio::test]
async fn test_multiple_tracks() {
    assert_extracted(2, &["Game v1.0.1.bin", "Game v1.0.2.bin"]).await;
}

#[tokio::test]
async fn test_single_track() {
    assert_extracted(1, &["Game v1.0.bin"]).await;
}
