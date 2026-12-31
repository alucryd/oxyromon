use super::*;

#[tokio::test]
async fn test() {
    for format in [
        "7Z", "CHD", "CSO", "JB", "NSZ", "ORE", "ORIGINAL", "RVZ", "WUX", "ZIP", "ZSO",
    ] {
        for has_sheet in [false, true] {
            // given
            let set = gdi_only_set(50);
            let imported: &[(&str, &[u8])] = if has_sheet {
                &[("disc.gdi", &set[0].1)]
            } else {
                &[]
            };
            let mut env = library_with_files(&[("Game A", &as_roms(&set))], imported).await;
            let system = env.system().await;
            env.set_string("PREFER_FORMAT", format, system.id).await;
            let dump = gdi_only_chd(&env, &set, "dump").await;
            let bytes = std::fs::read(&dump).unwrap();

            // when
            import_with_output(&mut env, &["-u", "skip"], &dump).await;

            let directory = env.system_directory(&system).await;
            let chd_path = directory.join("Game A.chd");
            // then beside its sheet, the CHD goes back to the set's tracks
            if format == "ORIGINAL" && has_sheet {
                assert!(!chd_path.exists());
                for (name, bytes) in &set {
                    assert!(
                        std::fs::read(directory.join("Game A").join(name)).unwrap() == *bytes,
                        "{name}"
                    );
                }
                assert_eq!(romfiles_on_disk(&mut env).await, set.len());
                continue;
            }

            // or in an archive with it
            if matches!(format, "7Z" | "ZIP") && has_sheet {
                assert!(!chd_path.exists());
                let archive_path = chd_path.with_extension(format.to_lowercase());
                assert_eq!(rom_names_at(&mut env, &archive_path).await.len(), set.len());
                assert_eq!(romfiles_on_disk(&mut env).await, 1);
                continue;
            }

            // then the CHD is imported as it is
            assert!(std::fs::read(&chd_path).unwrap() == bytes, "{format}");
            assert_eq!(
                rom_names_at(&mut env, &chd_path).await,
                ["track01.iso", "track02.raw", "track03.iso"]
            );
            assert_eq!(romfiles_on_disk(&mut env).await, 1 + imported.len());
        }
    }
}
