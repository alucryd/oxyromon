use super::*;
use crate::test_support::{TestEnv, logiqx_dat};

#[tokio::test]
async fn test() {
    // given two systems and two GDI folders of the first's, one also holding a ROM of the
    // second's
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    let other_dat = env.tmp_directory.join("Sega - Other.dat");
    std::fs::write(
        &other_dat,
        logiqx_dat("Sega - Other", &[("Other", &[("Other.rom", b"other")])]),
    )
    .unwrap();
    for dat_path in [&set.dat_path, &other_dat] {
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let (folder_a, folder_b) = (&set.games[0].folder, &set.games[1].folder);
    std::fs::write(folder_b.join("Other.rom"), b"other").unwrap();

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        "-s",
        "Sega - %",
        folder_a.to_str().unwrap(),
        folder_b.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the first folder, gone once the first system had it all, stopped nothing, and what
    // that system left of the second went to the other
    assert!(!folder_a.exists());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 11);
    assert!(romfiles.iter().any(|rf| rf.path.ends_with("Other.rom")));

    // and a path that never was is still an error
    let error = env
        .run(&[
            "import-roms",
            "-u",
            "skip",
            "-s",
            "Sega - %",
            folder_a.to_str().unwrap(),
        ])
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("canonicalized path"),
        "{error:#}"
    );
}
