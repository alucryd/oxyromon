use super::*;
use crate::test_support::{RecordingTerm, TestEnv, logiqx_dat, synthetic_bytes};

/// Imports with `args` a GD-ROM CHD whose tracks a DAT lists as a GDI
/// extraction gives them, in a game without a sheet: check-roms would extract
/// them as CUE/BIN, to other tracks. Returns the environment and where the CHD
/// was.
async fn import(args: &[&str]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let game_name = "Gdrom Game (USA)";
    let gdi_dir = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&gdi_dir).unwrap();
    std::fs::write(
        gdi_dir.join("disc.gdi"),
        b"3\n1 0 4 2048 track01.iso 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.iso 0\n",
    )
    .unwrap();
    // as in `gdi_only_set`, track 1 runs right up to track 2
    let tracks = [
        ("track01.iso", synthetic_bytes(450 * 2048, 51, 1)),
        ("track02.raw", synthetic_bytes(16 * 2352, 51, 2)),
        ("track03.iso", synthetic_bytes(16 * 2048, 51, 3)),
    ];
    for (name, bytes) in &tracks {
        std::fs::write(gdi_dir.join(name), bytes).unwrap();
    }
    let roms = tracks
        .each_ref()
        .map(|(name, bytes)| (*name, bytes.as_slice()));
    let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
    std::fs::write(
        &dat_path,
        logiqx_dat("Sega - Dreamcast", &[(game_name, roms.as_slice())]),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let chd_path = gdi_chd(&env, &gdi_dir.join("disc.gdi"), "standalone-gdi").await;

    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let mut argv = vec!["import-roms", "-u", "skip"];
    argv.extend(args);
    argv.push(chd_path.to_str().unwrap());
    env.run(&argv).await.unwrap();

    let system = env.system().await;
    assert!(env.roms_with_romfiles(&system).await.is_empty());
    let output = term.contents();
    assert!(output.contains("CRC mismatch"), "{output}");
    (env, chd_path)
}

#[tokio::test]
async fn test() {
    // when, then it is left where it is
    let (mut env, chd_path) = import(&[]).await;
    assert!(chd_path.is_file());
    assert!(env.romfiles().await.is_empty());
}

#[tokio::test]
async fn test_trash() {
    // when, then it is trashed as an invalid file
    let (mut env, chd_path) = import(&["-t"]).await;
    assert!(!chd_path.exists());
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("Trash"), "{}", romfile.path);
    assert!(env.romfile_path(&romfile).is_file());
}

#[tokio::test]
async fn test_delete() {
    // when, then it is deleted as an invalid file
    let (mut env, chd_path) = import(&["-d"]).await;
    assert!(!chd_path.exists());
    assert!(env.romfiles().await.is_empty());
}
