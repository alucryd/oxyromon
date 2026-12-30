use super::*;

/// Its sheet comes after the CHD, and `IP.BIN` last.
#[tokio::test]
async fn test() {
    for format in ["7Z", "ZIP"] {
        // given
        let mut set = gdi_only_set(50).to_vec();
        set.push(("IP.BIN", crate::test_support::synthetic_bytes(512, 50, 4)));
        let mut env = library_with_files(&[("Game A", &as_roms(&set))], &[]).await;
        let system = env.system().await;
        env.set_string("PREFER_FORMAT", format, system.id).await;
        let dump = gdi_only_chd(&env, &set, "dump").await;
        let folder = env.tmp_directory.join("sets").join("dump");
        import_with_output(&mut env, &["-u", "skip"], &dump).await;

        // when
        let output = import_with_output(&mut env, &["-u", "skip"], &folder.join("disc.gdi")).await;

        // then
        assert!(
            output.contains("\"IP.BIN\" of \"Game A\" is missing, skipping"),
            "{output}"
        );
        let directory = env.system_directory(&system).await;
        let archive_path = directory
            .join("Game A")
            .with_extension(format.to_lowercase());
        assert!(directory.join("Game A.chd").is_file());
        assert!(directory.join("Game A/disc.gdi").is_file());
        assert!(!archive_path.exists());

        // when
        let output = import_with_output(&mut env, &["-u", "skip"], &folder.join("IP.BIN")).await;

        // then
        assert!(!output.contains("Auto-conversion"), "{output}");
        assert_eq!(rom_names_at(&mut env, &archive_path).await.len(), set.len());
        assert_eq!(romfiles_on_disk(&mut env).await, 1);
    }
}
