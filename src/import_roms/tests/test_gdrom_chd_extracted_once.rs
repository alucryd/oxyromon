use super::*;
use crate::test_support::{TestEnv, create_cd_chd};

/// Imports the CHD of `files`, a set that a CUE/BIN extraction gives back, and a copy of it with
/// `-t`: checks that neither is extracted as GDI, and that the copy stays.
async fn assert_extracted_once(files: &[(&str, Vec<u8>)], names: &[&str]) {
    // given
    let mut env = library_with_files(&[("Game A", &as_roms(files))], &[]).await;
    let folder = env.tmp_directory.join("set");
    std::fs::create_dir(&folder).unwrap();
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    let dump = env.tmp_directory.join("dump.chd");
    create_cd_chd(&folder.join(files[0].0), &dump).await;
    let copy = env.tmp_directory.join("copy.chd");
    std::fs::copy(&dump, &copy).unwrap();

    // when
    let output = import_with_output(&mut env, &["-u", "skip", "-t"], &dump).await;

    // then
    assert_eq!(output.matches("Extracting \"").count(), 1, "{output}");
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game A.chd");
    assert_eq!(rom_names_at(&mut env, &chd_path).await, names);

    // when
    let output = import_with_output(&mut env, &["-u", "skip", "-t"], &copy).await;

    // then
    assert_eq!(output.matches("Extracting \"").count(), 1, "{output}");
    assert!(copy.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await, 1);
}

#[tokio::test]
async fn test_gdi_set() {
    // given a gap between tracks 1 and 2, as in most sets
    let mut files = gdi_only_set(44);
    files[1].1.truncate(16 * 2048);
    assert_extracted_once(&files, &["track01.iso", "track02.raw", "track03.iso"]).await;
}

#[tokio::test]
async fn test_cue_bin_game() {
    // given a game that lists the tracks a CUE/BIN extraction gives
    let env = TestEnv::new().await;
    let dump = gdi_only_chd(&env, &gdi_only_set(45), "dump").await;
    let tracks = cue_bin_tracks(&env, &dump).await;
    let names = [
        "Game A (Track 1).bin",
        "Game A (Track 2).bin",
        "Game A (Track 3).bin",
    ];
    let files: Vec<(&str, Vec<u8>)> = names.into_iter().zip(tracks).collect();
    let mut env = library_with_files(&[("Game A", &as_roms(&files))], &[]).await;
    let copy = env.tmp_directory.join("copy.chd");
    std::fs::copy(&dump, &copy).unwrap();

    for (path, is_left) in [(&dump, false), (&copy, true)] {
        // when
        let output = import_with_output(&mut env, &["-u", "skip", "-t"], path).await;

        // then
        assert_eq!(output.matches("Extracting \"").count(), 1, "{output}");
        assert_eq!(path.is_file(), is_left);
        let system = env.system().await;
        let chd_path = env.system_directory(&system).await.join("Game A.chd");
        assert_eq!(rom_names_at(&mut env, &chd_path).await, names);
    }
}
