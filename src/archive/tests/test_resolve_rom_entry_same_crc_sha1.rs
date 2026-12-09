use super::*;
use crate::test_support::{TestEnv, with_target_crc32, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x1234_5678;
    let parent_data = with_target_crc32(b"parent-payload--", target_crc);
    let clone_data = with_target_crc32(b"cloneA-payload--", target_crc);
    assert_eq!(parent_data.len(), clone_data.len());
    assert_eq!(crc32fast::hash(&parent_data), crc32fast::hash(&clone_data));
    assert_ne!(parent_data, clone_data);

    let zip_path = env.tmp_directory.join("collision.zip");
    write_zip(
        &zip_path,
        &[
            ("prog.rom", &parent_data),
            ("clone_a/prog.rom", &clone_data),
        ],
        CompressionMethod::Zstd,
    );

    let sz_path = env.tmp_directory.join("collision.7z");
    {
        let mut writer = ArchiveWriter::create(&sz_path).unwrap();
        writer
            .push_archive_entry(
                ArchiveEntry::new_file("prog.rom"),
                Some(parent_data.as_slice()),
            )
            .unwrap();
        writer
            .push_archive_entry(
                ArchiveEntry::new_file("clone_a/prog.rom"),
                Some(clone_data.as_slice()),
            )
            .unwrap();
        writer.finish().unwrap();
    }

    let parent_rom = make_rom("prog.rom", &parent_data);
    let clone_rom = make_rom("prog.rom", &clone_data);

    for archive_path in [&zip_path, &sz_path] {
        let entries = parse_archive_entries(archive_path).await.unwrap();

        let resolved_clone = resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            archive_path,
            &entries,
            &clone_rom,
            None,
        )
        .await
        .unwrap();
        assert_eq!(resolved_clone.0, "clone_a/prog.rom");

        let resolved_parent = resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            archive_path,
            &entries,
            &parent_rom,
            None,
        )
        .await
        .unwrap();
        assert_eq!(resolved_parent.0, "prog.rom");

        let mut bad_rom = make_rom("prog.rom", &clone_data);
        bad_rom.sha1 = Some("0".repeat(40));
        assert!(
            resolve_rom_entry(
                &mut env.connection,
                &env.progress_bar,
                archive_path,
                &entries,
                &bad_rom,
                Some("clone_a"),
            )
            .await
            .is_err()
        );
    }
}
