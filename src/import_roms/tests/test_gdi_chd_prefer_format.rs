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

            // then the CHD is imported as it is
            let chd_path = env.system_directory(&system).await.join("Game A.chd");
            assert!(std::fs::read(&chd_path).unwrap() == bytes, "{format}");
            assert_eq!(
                rom_names_at(&mut env, &chd_path).await,
                ["track01.iso", "track02.raw", "track03.iso"]
            );
            assert_eq!(romfiles_on_disk(&mut env).await, 1 + imported.len());
        }
    }
}
