use super::*;

const TO_ORIGINAL: [&str; 4] = ["convert-roms", "-f", "ORIGINAL", "-a"];

/// The last game left in the ZIP of a merged set is alone in it once the ZIP is
/// recompressed, and the ZIP has the name of its parent, already extracted.
#[tokio::test]
async fn test_recompressed_before() {
    for check in [&[][..], &["--no-check"]] {
        // given
        let (mut env, directory) = merged_set(&MERGED_ZIP).await;
        for game in ["parent", "clone_shared"] {
            let args = [&TO_ORIGINAL[..], &["-g", game]].concat();
            env.run(&args).await.unwrap();
        }
        let recompress = ["convert-roms", "-f", "ZIP", "-a", "-r", "-g", "clone_sub"];
        env.run(&[&recompress[..], check].concat()).await.unwrap();
        let zip_path = directory.join("parent.zip");
        assert_eq!(zip_manifest(&zip_path).len(), 2);

        // when
        env.run(&[&TO_ORIGINAL[..], check].concat()).await.unwrap();

        // then
        assert!(!zip_path.exists());
        assert_roms_kept(&mut env, &MERGED_SET_ROMS).await;
        for (game, name, data) in &MERGED_SET_ROMS[1..] {
            let path = directory.join(game).join(name);
            assert_eq!(std::fs::read(&path).unwrap(), *data, "{game}: {name}");
        }
    }
}

/// The clone lists every ROM of the ZIP, its parent's included, as its own: the
/// ZIP holds no more than its ROMs, but has its parent's name.
#[tokio::test]
async fn test_every_rom_listed() {
    // the names have the parent converted first
    let roms = [("shared.rom", SHARED_ROM), ("unique.rom", CLONE_ONLY_ROM)];
    let damaged = vec![b'x'; CLONE_ONLY_ROM.len()];
    for is_damaged in [true, false] {
        // given
        let (mut env, directory) = parent_and_clone(&roms, &roms).await;
        let zip_path = directory.join("parent.zip");
        if is_damaged {
            write_zstd_zip(&zip_path, &[roms[0], ("unique.rom", &damaged)]);
        }

        // when
        env.run(&TO_ORIGINAL).await.unwrap();

        // then
        let path = directory.join("parent").join("shared.rom");
        assert_eq!(std::fs::read(path).unwrap(), SHARED_ROM);
        assert_eq!(zip_path.exists(), is_damaged);
        for (name, data) in roms {
            let path = directory.join("zclone").join(name);
            assert_eq!(path.exists(), !is_damaged, "{name}");
            if !is_damaged {
                assert_eq!(std::fs::read(path).unwrap(), data, "{name}");
            }
        }
        let kept = [
            ("parent", "shared.rom", SHARED_ROM),
            ("zclone", "shared.rom", SHARED_ROM),
            ("zclone", "unique.rom", CLONE_ONLY_ROM),
        ];
        assert_roms_kept(&mut env, &kept[..if is_damaged { 2 } else { 3 }]).await;
    }
}
