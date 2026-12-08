use super::*;
use crate::test_support::{TestEnv, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let payload = b"attacker-controlled-bytes";
    let zip_path = env.tmp_directory.join("traversal.zip");
    let extract_dir = env.tmp_directory.join("sub").join("extract");
    std::fs::create_dir_all(&extract_dir).unwrap();

    let escaped_dir = env.tmp_directory.join("escaped_dir");
    let escaped_file = escaped_dir.join("prog.rom");

    write_zip(
        &zip_path,
        &[
            ("../../escaped_dir/prog.rom", payload),
            ("/etc/prog.rom", payload),
            ("a/../prog.rom", payload),
            ("..\\escaped_dir\\prog.rom", payload),
        ],
        CompressionMethod::Stored,
    );

    assert!(!entry_matches("../../escaped_dir/prog.rom", "prog.rom"));
    assert!(!entry_matches("/etc/prog.rom", "prog.rom"));
    assert!(!entry_matches("a/../prog.rom", "prog.rom"));
    assert!(!entry_matches("..\\escaped_dir\\prog.rom", "prog.rom"));

    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let rom = make_rom("prog.rom", payload);
    assert!(
        resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &entries,
            &rom,
            None,
        )
        .await
        .is_err()
    );

    for (entry_name, size, crc) in &entries {
        let archive_romfile = ArchiveRomfile {
            romfile: CommonRomfile::from_path(&zip_path).unwrap(),
            path: entry_name.clone(),
            archive_type: ArchiveType::Zip,
            size: *size,
            crc: crc.clone(),
        };
        let err = archive_romfile
            .to_common(&env.progress_bar, &extract_dir)
            .await
            .err()
            .expect("extract must reject unsafe member paths");
        assert!(
            err.to_string().contains("Unsafe archive entry path"),
            "unexpected error for {entry_name}: {err:#}"
        );
    }

    assert!(!escaped_dir.exists());
    assert!(!escaped_file.exists());
}
