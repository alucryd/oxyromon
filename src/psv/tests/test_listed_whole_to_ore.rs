use super::*;

/// A dump that its DAT lists whole, header included, goes to ORE and comes back.
#[tokio::test]
async fn a_sound_dump() {
    for (extension, magic) in [("psv", b"PSV\0"), ("vci", b"VCI\0")] {
        // given
        let mut env = TestEnv::new().await;
        let bytes = vita::psv(&vita::card().img, magic);
        setup(&mut env, "Sony - PlayStation Vita (VCI)", extension, &bytes).await;
        let dump = stage(&env, &format!("dump.{extension}"), &bytes);
        env.run(&["import-roms", "--as-is", dump.to_str().unwrap()])
            .await
            .unwrap();

        for (format, new_extension) in [("ORE", "ore"), ("ORIGINAL", extension)] {
            // when
            env.run(&["convert-roms", "-f", format, "-a"])
                .await
                .unwrap();
            env.run(&["check-roms", "-a"]).await.unwrap();

            // then
            let romfile = env.single_romfile().await;
            assert!(
                romfile.path.ends_with(&format!("/{GAME}.{new_extension}")),
                "{format}: {}",
                romfile.path
            );
            assert!(!romfile.path.contains("/Trash/"), "{format}");
        }
        let romfile = env.single_romfile().await;
        assert_eq!(std::fs::read(env.romfile_path(&romfile)).unwrap(), bytes);
    }
}

/// An ORE of a dump damaged in its header, which the image's hash leaves out.
#[tokio::test]
async fn a_damaged_dump() {
    for (extension, magic) in [("psv", b"PSV\0"), ("vci", b"VCI\0")] {
        // given
        let mut env = TestEnv::new().await;
        let mut bytes = vita::psv(&vita::card().img, magic);
        setup(&mut env, "Sony - PlayStation Vita (VCI)", extension, &bytes).await;
        let dump = stage(&env, &format!("dump.{extension}"), &bytes);
        env.run(&["import-roms", "--as-is", dump.to_str().unwrap()])
            .await
            .unwrap();
        let romfile = env.single_romfile().await;
        bytes[0x100] ^= 1;
        std::fs::write(env.romfile_path(&romfile), &bytes).unwrap();
        env.run(&["convert-roms", "-f", "ORE", "-a", "--no-check"])
            .await
            .unwrap();

        // when
        env.run(&["check-roms", "-a"]).await.unwrap();

        // then
        let romfile = env.single_romfile().await;
        assert!(
            romfile.path.ends_with(&format!("/Trash/{GAME}.ore")),
            "{extension}: {}",
            romfile.path
        );
    }
}
