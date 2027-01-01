use super::*;
use crate::test_support::{DAT, TestEnv, dir_entry_names};

async fn export_error(env: &mut TestEnv, destination: &Path) -> String {
    env.run(&[
        "export-roms",
        "-s",
        "%",
        "-f",
        "ISO",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap_err()
    .to_string()
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn archived_iso_to_unwritable_directory() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    let archive = env.fixture("Test Game (USA, Europe).iso.7z").await;
    env.import_roms(&[&archive]).await;

    // when
    // root cannot write there either
    let error = export_error(&mut env, Path::new("/proc")).await;

    // then
    assert_eq!(
        error,
        "Failed to export \"Test Game (USA, Europe) (ISO).iso\" to \"/proc\""
    );
}

#[tokio::test]
async fn cue_bin_over_directory() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    let mut paths = vec![];
    for name in [
        "Test Game (USA, Europe) (Multiple Tracks).cue",
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
    ] {
        paths.push(env.fixture(name).await);
    }
    env.import_roms(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>())
        .await;
    let destination = env.tmp_directory.join("destination");
    let iso = "Test Game (USA, Europe) (CUE BIN).iso";
    let iso_path = destination.join(iso);
    std::fs::create_dir_all(&iso_path).unwrap();
    // as the message names it
    let iso_path = iso_path.canonicalize().unwrap();

    // when
    let error = export_error(&mut env, &destination).await;

    // then
    assert_eq!(
        error,
        format!("Failed to create \"{}\"", iso_path.display())
    );
    assert!(iso_path.is_dir());
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from([iso.to_owned()])
    );
}
