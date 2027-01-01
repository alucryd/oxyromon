use super::*;

/// A dump that its DAT lists whole, header included, is checked by its own hash.
#[tokio::test]
async fn test() {
    for (extension, magic) in [("psv", b"PSV\0"), ("vci", b"VCI\0")] {
        for is_damaged in [false, true] {
            // given
            let mut env = TestEnv::new().await;
            let mut bytes = vita::psv(&vita::card().img, magic);
            setup(&mut env, "Sony - PlayStation Vita (VCI)", extension, &bytes).await;
            let dump = stage(&env, &format!("dump.{extension}"), &bytes);
            env.run(&["import-roms", "--as-is", dump.to_str().unwrap()])
                .await
                .unwrap();
            let romfile = env.single_romfile().await;
            if is_damaged {
                // in the header, which the image's hash leaves out
                bytes[0x100] ^= 1;
                std::fs::write(env.romfile_path(&romfile), &bytes).unwrap();
            }

            // when
            env.run(&["check-roms", "-a"]).await.unwrap();

            // then
            let romfile = env.single_romfile().await;
            assert_eq!(romfile.path.contains("/Trash/"), is_damaged, "{extension}");
        }
    }
}
