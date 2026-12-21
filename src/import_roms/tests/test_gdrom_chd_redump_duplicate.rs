use super::*;
use crate::test_support::{RecordingTerm, TestEnv, logiqx_dat, synthetic_bytes};

#[tokio::test]
async fn test() {
    // given a GD-ROM CHD, listed in the DAT as Redump's CUE/BIN, already imported
    let mut env = TestEnv::new().await;
    let game_name = "Redump Gdrom Game (USA)";
    let gdi_dir = env.tmp_directory.join("staging").join("gdi");
    std::fs::create_dir_all(&gdi_dir).unwrap();
    std::fs::write(
        gdi_dir.join("disc.gdi"),
        b"3\n1 0 4 2048 track01.iso 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.iso 0\n",
    )
    .unwrap();
    std::fs::write(
        gdi_dir.join("track01.iso"),
        synthetic_bytes(450 * 2048, 41, 1),
    )
    .unwrap();
    std::fs::write(
        gdi_dir.join("track02.raw"),
        synthetic_bytes(16 * 2352, 99, 2),
    )
    .unwrap();
    std::fs::write(
        gdi_dir.join("track03.iso"),
        synthetic_bytes(16 * 2048, 41, 3),
    )
    .unwrap();
    let chd_path = gdi_chd(&env, &gdi_dir.join("disc.gdi"), "standalone-gdi").await;

    let cue_bin_directory = env.tmp_directory.join("cue-bin-extract");
    std::fs::create_dir(&cue_bin_directory).unwrap();
    let tracks: Vec<Vec<u8>> = CommonRomfile::from_path(&chd_path)
        .unwrap()
        .as_chd()
        .await
        .unwrap()
        .to_cue_bin(&env.progress_bar, &cue_bin_directory, None, &[], true)
        .await
        .unwrap()
        .bin_romfiles
        .iter()
        .map(|bin_romfile| std::fs::read(&bin_romfile.path).unwrap())
        .collect();
    let dat = logiqx_dat(
        "Sega - Dreamcast",
        &[(
            game_name,
            &[
                (
                    "Redump Gdrom Game (USA) (Track 1).bin",
                    tracks[0].as_slice(),
                ),
                (
                    "Redump Gdrom Game (USA) (Track 2).bin",
                    tracks[1].as_slice(),
                ),
                (
                    "Redump Gdrom Game (USA) (Track 3).bin",
                    tracks[2].as_slice(),
                ),
            ],
        )],
    );
    let dat_path = env.tmp_directory.join("redump.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let duplicate = env.tmp_directory.join("dup-redump.chd");
    std::fs::copy(&chd_path, &duplicate).unwrap();
    env.run(&["import-roms", "-u", "skip", chd_path.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(env.romfiles().await.len(), 1);

    // when a copy of it is imported again with -t
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        "-t",
        duplicate.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the copy is neither trashed nor extracted a second time, as a GDI set
    assert!(
        duplicate.is_file(),
        "duplicate Redump GD-ROM CHD was moved or trashed"
    );
    assert_eq!(env.romfiles().await.len(), 1);
    let output = term.contents();
    assert_eq!(
        output.matches("Extracting \"dup-redump.chd\"").count(),
        1,
        "duplicate Redump GD-ROM CHD must be extracted once, as CUE/BIN, got:\n{output}"
    );
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }
}
