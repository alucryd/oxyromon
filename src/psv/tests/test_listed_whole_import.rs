use super::*;

const SYSTEM: &str = "Sony - PlayStation Vita (VCI)";
const IMAGE_SYSTEM: &str = "Sony - PlayStation Vita (PSVgameSD)";

/// The ORE of `bytes`, a dump its DAT lists whole, as another library made it.
async fn ore_of(extension: &str, bytes: &[u8]) -> Vec<u8> {
    let mut env = TestEnv::new().await;
    setup(&mut env, SYSTEM, extension, bytes).await;
    let dump = stage(&env, &format!("dump.{extension}"), bytes);
    env.run(&["import-roms", "--as-is", dump.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let romfile = env.single_romfile().await;
    assert!(romfile.path.ends_with(".ore"), "{}", romfile.path);
    std::fs::read(env.romfile_path(&romfile)).unwrap()
}

/// A dump that its DAT lists whole, header included, is found by its own hash,
/// loose or in its ORE, and not taken for a file that nothing lists.
#[tokio::test]
async fn a_sound_dump() {
    for (extension, magic) in [("psv", b"PSV\0"), ("vci", b"VCI\0")] {
        let bytes = vita::psv(&vita::card().img, magic);
        let ore = ore_of(extension, &bytes).await;
        for (file_extension, file) in [(extension, &bytes), ("ore", &ore)] {
            for flag in ["--trash", "--delete"] {
                // given
                let mut env = TestEnv::new().await;
                setup(&mut env, SYSTEM, extension, &bytes).await;
                let path = stage(&env, &format!("dump.{file_extension}"), file);

                // when
                env.run(&["import-roms", flag, path.to_str().unwrap()])
                    .await
                    .unwrap();
                env.run(&["check-roms", "-a"]).await.unwrap();

                // then
                let romfile = env.single_romfile().await;
                assert!(
                    romfile.path.ends_with(&format!("/{GAME}.{file_extension}")),
                    "{flag}: {}",
                    romfile.path
                );
                assert!(!romfile.path.contains("/Trash/"), "{}", romfile.path);
                assert_eq!(&std::fs::read(env.romfile_path(&romfile)).unwrap(), file);
            }
        }
    }
}

/// A dump damaged in its header, which the image's hash leaves out, matches nothing.
#[tokio::test]
async fn a_damaged_dump() {
    for (extension, magic) in [("psv", b"PSV\0"), ("vci", b"VCI\0")] {
        let bytes = vita::psv(&vita::card().img, magic);
        let mut damaged = bytes.clone();
        damaged[0x100] ^= 1;
        let ore = ore_of(extension, &damaged).await;
        for (file_extension, file) in [(extension, &damaged), ("ore", &ore)] {
            // given
            let mut env = TestEnv::new().await;
            setup(&mut env, SYSTEM, extension, &bytes).await;
            let path = stage(&env, &format!("dump.{file_extension}"), file);

            // when
            env.import_roms(&[&path]).await;

            // then
            assert!(env.romfiles().await.is_empty(), "{file_extension}");
            assert!(path.is_file(), "{file_extension}");
        }
    }
}

/// A loose dump is named as `--as-is` names it, by the custom extension too.
#[tokio::test]
async fn a_custom_extension() {
    // given
    let mut env = TestEnv::new().await;
    let bytes = vita::psv(&vita::card().img, b"VCI\0");
    setup_with(&mut env, SYSTEM, "vci", &bytes, &["-e", "vita"]).await;
    let dump = stage(&env, "dump.vci", &bytes);

    // when
    env.import_roms(&[&dump]).await;

    // then, before sort-roms could name it so
    let romfile = env.single_romfile().await;
    assert!(
        romfile.path.ends_with(&format!("/{GAME}.vita")),
        "{}",
        romfile.path
    );
}

/// A dump whose image another DAT has already is no duplicate while a DAT that
/// lists it whole lacks it.
#[tokio::test]
async fn an_image_already_imported() {
    let card = vita::card();
    let bytes = vita::psv(&card.img, b"VCI\0");
    let ore = ore_of("vci", &bytes).await;
    for (extension, file) in [("vci", &bytes), ("ore", &ore)] {
        for flag in ["--trash", "--delete"] {
            // given
            let mut env = TestEnv::new().await;
            setup(&mut env, IMAGE_SYSTEM, "img", &card.img).await;
            let psv = stage(&env, "dump.psv", &vita::psv(&card.img, b"PSV\0"));
            env.import_roms(&[&psv]).await;
            setup(&mut env, SYSTEM, "vci", &bytes).await;
            let path = stage(&env, &format!("dump.{extension}"), file);

            // when
            env.run(&["import-roms", flag, path.to_str().unwrap()])
                .await
                .unwrap();

            // then
            let romfiles = env.romfiles().await;
            assert_eq!(romfiles.len(), 2, "{extension}, {flag}");
            let romfile = romfiles
                .iter()
                .find(|romfile| romfile.path.ends_with(&format!("/{GAME}.{extension}")))
                .unwrap();
            assert!(!romfile.path.contains("Trash/"), "{}", romfile.path);
            assert_eq!(&std::fs::read(env.romfile_path(romfile)).unwrap(), file);

            // when it is imported again, then it is a duplicate
            let path = stage(&env, &format!("dump.{extension}"), file);
            env.run(&["import-roms", "--delete", path.to_str().unwrap()])
                .await
                .unwrap();
            assert_eq!(env.romfiles().await.len(), 2, "{extension}, {flag}");
            assert!(!path.exists(), "{extension}, {flag}");
        }
    }
}

/// The file that the library's symlink to an image's dump leads to stays where
/// it is, whether or not a DAT that lists it whole has the dump.
#[tokio::test]
async fn the_target_of_a_library_symlink() {
    let card = vita::card();
    let bytes = vita::psv(&card.img, b"VCI\0");
    let ore = ore_of("vci", &bytes).await;
    for (extension, file) in [("vci", &bytes), ("ore", &ore)] {
        for is_held in [false, true] {
            // given
            let mut env = TestEnv::new().await;
            setup(&mut env, IMAGE_SYSTEM, "img", &card.img).await;
            let dump = stage(&env, &format!("dump.{extension}"), file);
            env.import_roms(&[&dump]).await;
            let romfile = env.single_romfile().await;
            let link = env.romfile_path(&romfile);
            std::fs::rename(&link, &dump).unwrap();
            std::os::unix::fs::symlink(&dump, &link).unwrap();
            env.import_games_dat(SYSTEM, "20260101", &[("Whole", &[("Whole.vci", &bytes)])])
                .await;
            if is_held {
                let copy = stage(&env, &format!("copy.{extension}"), file);
                env.import_roms(&[&copy]).await;
                assert_eq!(env.romfiles().await.len(), 2);
            }

            for flags in [&[][..], &["--trash"], &["--delete"]] {
                // when
                env.assert_import_keeps_library(flags, &dump).await;

                // then
                assert_eq!(&std::fs::read(&link).unwrap(), file, "{flags:?}");
            }
        }
    }
}

/// Nor is a dump a duplicate when several games list it whole and none is chosen.
#[tokio::test]
async fn an_image_already_imported_and_several_games() {
    // given
    let card = vita::card();
    let bytes = vita::psv(&card.img, b"VCI\0");
    let mut env = TestEnv::new().await;
    setup(&mut env, IMAGE_SYSTEM, "img", &card.img).await;
    let psv = stage(&env, "dump.psv", &vita::psv(&card.img, b"PSV\0"));
    env.import_roms(&[&psv]).await;
    env.import_games_dat(
        SYSTEM,
        "20260101",
        &[("A", &[("A.vci", &bytes)]), ("B", &[("B.vci", &bytes)])],
    )
    .await;
    let dump = stage(&env, "dump.vci", &bytes);

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        "--delete",
        dump.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(dump.is_file());
    env.single_romfile().await;
}
