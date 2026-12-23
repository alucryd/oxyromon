use crate::test_support::{TestEnv, rom_hashes};

#[tokio::test]
async fn test() {
    // given a library holding a patch, with the delta made from it, and a
    // playlist: files of the library that no DAT lists
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let system = env.system().await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id.to_string();
    let patch_path = env.fixture("Test Game (USA, Europe).bps").await;
    env.run(&[
        "import-patches",
        patch_path.to_str().unwrap(),
        "--rom",
        &rom_id,
    ])
    .await
    .unwrap();
    env.import_dats(&["Test System (20230105) (Multiple Discs).dat"])
        .await;
    for disc in [
        "Test Game (USA, Europe) (Disc 1).iso",
        "Test Game (USA, Europe) (Disc 2).iso",
    ] {
        let path = env.fixture(disc).await;
        env.import_roms(&[&path]).await;
    }
    env.run(&["generate-playlists", "-a"]).await.unwrap();
    let paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    for extension in [".bps", ".flux", ".m3u"] {
        assert!(
            paths.iter().any(|path| path.ends_with(extension)),
            "no {extension} in {paths:?}"
        );
    }
    let library = env.rom_directory.clone();

    // when the library is imported again, then they stay
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}

#[tokio::test]
async fn patch_another_dat_lists_as_a_rom() {
    // given
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let system = env.system().await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id.to_string();
    let patch = "Test Game (USA, Europe).bps";
    let (size, crc, md5, sha1) = rom_hashes(&std::fs::read(env.fixture_source(patch)).unwrap());
    let patch_path = env.fixture(patch).await;
    env.run(&[
        "import-patches",
        patch_path.to_str().unwrap(),
        "--rom",
        &rom_id,
    ])
    .await
    .unwrap();
    env.import_dat_replacing(
        "Test System (20210402) (Headered).dat",
        &[
            ("Test System (Headered)", "Patches"),
            ("<clrmamepro header=\"header.xml\" />", ""),
            ("Test Game (USA, Europe).rom", patch),
            ("size=\"256\"", &format!("size=\"{size}\"")),
            ("cc721e14", &crc),
            ("c1fe7a7ed317bd069b0cb7bdbc40be01", &md5),
            ("4b3e49f0f22c7ce5f1eb7c30a2bbd6fb4fdc6f3d", &sha1),
        ],
    )
    .await;
    let library = env.rom_directory.clone();

    // when, then
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
