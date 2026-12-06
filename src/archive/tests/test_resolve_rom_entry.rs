use super::*;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32};
use std::io::Write;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn make_rom(name: &str, data: &[u8]) -> Rom {
    let (size, crc, md5, sha1) = rom_hashes(data);
    Rom {
        id: 1,
        name: name.to_string(),
        bios: false,
        disk: false,
        size: size as i64,
        crc: Some(crc),
        md5: Some(md5),
        sha1: Some(sha1),
        rom_status: None,
        game_id: 1,
        romfile_id: None,
        parent_id: None,
        original: false,
    }
}

#[tokio::test]
async fn test_resolve_rom_entry_name_collision_by_size_crc_and_game_dir() {
    let mut env = TestEnv::new().await;
    let zip_path = env.tmp_directory.join("merged.zip");
    let parent_data = b"parent prog.rom content";
    let clone_data = b"clone_a prog.rom content (different)";

    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(parent_data).unwrap();
        writer
            .start_file("clone_a/prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(clone_data).unwrap();
        writer.finish().unwrap();
    }

    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let parent_rom = make_rom("prog.rom", parent_data);
    let clone_rom = make_rom("prog.rom", clone_data);

    let resolved_parent = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &parent_rom,
        Some("parent"),
    )
    .await
    .unwrap();
    assert_eq!(resolved_parent.0, "prog.rom");

    let resolved_clone = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &clone_rom,
        Some("clone_a"),
    )
    .await
    .unwrap();
    assert_eq!(resolved_clone.0, "clone_a/prog.rom");

    // When two candidates have identical bytes, `<game>/<rom>` wins for the clone
    // and `<rom>` wins for the parent.
    let dup_zip = env.tmp_directory.join("identical.zip");
    {
        let file = File::create(&dup_zip).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(parent_data).unwrap();
        writer
            .start_file("clone_a/prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(parent_data).unwrap();
        writer.finish().unwrap();
    }
    let dup_entries = parse_archive_entries(&dup_zip).await.unwrap();
    let for_clone = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &dup_zip,
        &dup_entries,
        &parent_rom,
        Some("clone_a"),
    )
    .await
    .unwrap();
    assert_eq!(for_clone.0, "clone_a/prog.rom");

    let for_parent = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &dup_zip,
        &dup_entries,
        &parent_rom,
        Some("parent"),
    )
    .await
    .unwrap();
    assert_eq!(for_parent.0, "prog.rom");
}

#[tokio::test]
async fn test_resolve_rom_entry_same_crc_disambiguated_by_sha1_zip_and_7z() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x1234_5678;
    let parent_data = with_target_crc32(b"parent-payload--", target_crc);
    let clone_data = with_target_crc32(b"cloneA-payload--", target_crc);
    assert_eq!(parent_data.len(), clone_data.len());
    assert_eq!(crc32fast::hash(&parent_data), crc32fast::hash(&clone_data));
    assert_ne!(parent_data, clone_data);

    let zip_path = env.tmp_directory.join("collision.zip");
    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "prog.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Zstd),
            )
            .unwrap();
        writer.write_all(&parent_data).unwrap();
        writer
            .start_file(
                "clone_a/prog.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Zstd),
            )
            .unwrap();
        writer.write_all(&clone_data).unwrap();
        writer.finish().unwrap();
    }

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

#[tokio::test]
async fn test_resolve_rom_entry_zero_byte_crc_none_and_negative_size() {
    let mut env = TestEnv::new().await;
    let zip_path = env.tmp_directory.join("edge_cases.zip");
    let non_empty = b"non-empty-payload";

    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("rom.bin", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(non_empty).unwrap();
        writer
            .start_file("clone_empty/rom.bin", SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
    }

    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let empty_rom = make_rom("rom.bin", b"");
    let resolved_empty = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &empty_rom,
        None,
    )
    .await
    .unwrap();
    assert_eq!(resolved_empty.0, "clone_empty/rom.bin");

    // CRC-less ROM disambiguated by SHA1 alone
    let target_crc = 0x1122_3344;
    let a_data = with_target_crc32(b"alpha-payload---", target_crc);
    let b_data = with_target_crc32(b"bravo-payload---", target_crc);
    let nocrc_zip = env.tmp_directory.join("nocrc.zip");
    {
        let file = File::create(&nocrc_zip).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&a_data).unwrap();
        writer
            .start_file("clone_b/prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&b_data).unwrap();
        writer.finish().unwrap();
    }
    let nocrc_entries = parse_archive_entries(&nocrc_zip).await.unwrap();
    let mut b_rom_sha1_only = make_rom("prog.rom", &b_data);
    b_rom_sha1_only.crc = None;
    b_rom_sha1_only.md5 = None;
    let resolved_b = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &nocrc_zip,
        &nocrc_entries,
        &b_rom_sha1_only,
        None,
    )
    .await
    .unwrap();
    assert_eq!(resolved_b.0, "clone_b/prog.rom");

    // rom.size < 0 is rejected consistently across helpers
    let mut neg_rom = make_rom("prog.rom", &a_data);
    neg_rom.size = -1;
    assert!(!rom_matches_hashes(
        &neg_rom,
        a_data.len() as u64,
        neg_rom.crc.as_deref().unwrap(),
        neg_rom.md5.as_deref(),
        neg_rom.sha1.as_deref(),
    ));
    assert!(
        !archive_entry_matches_rom(
            &mut env.connection,
            &env.progress_bar,
            &nocrc_zip,
            &nocrc_entries[0],
            &neg_rom,
        )
        .await
        .unwrap()
    );
    assert!(
        resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            &nocrc_zip,
            &nocrc_entries,
            &neg_rom,
            None,
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn test_resolve_and_hash_multi_edge_cases() {
    let mut env = TestEnv::new().await;
    let payload_a = b"edge-case-payload-alpha";
    let payload_b = b"edge-case-payload-bravo";
    let zip_path = env.tmp_directory.join("edges.zip");
    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("a/prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(payload_a).unwrap();
        writer
            .start_file("b/prog.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(payload_a).unwrap();
        writer
            .start_file("c/other.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(payload_b).unwrap();
        writer.finish().unwrap();
    }
    let entries = parse_archive_entries(&zip_path).await.unwrap();

    // Missing entry error
    let missing_rom = make_rom("missing.rom", payload_a);
    assert!(
        resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &entries,
            &missing_rom,
            None,
        )
        .await
        .is_err()
    );

    // Collision size mismatch error
    let mut wrong_size = make_rom("prog.rom", payload_a);
    wrong_size.size = 999;
    assert!(
        resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &entries,
            &wrong_size,
            None,
        )
        .await
        .is_err()
    );

    // Collision CRC mismatch error
    let mut wrong_crc = make_rom("prog.rom", payload_a);
    wrong_crc.crc = Some("00000000".to_string());
    assert!(
        resolve_rom_entry(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &entries,
            &wrong_crc,
            None,
        )
        .await
        .is_err()
    );

    // archive_entry_matches_rom: CRC mismatch returns false; CRC-only match returns true
    assert!(
        !archive_entry_matches_rom(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &entries[0],
            &wrong_crc,
        )
        .await
        .unwrap()
    );
    let mut crc_only = make_rom("prog.rom", payload_a);
    crc_only.md5 = None;
    crc_only.sha1 = None;
    assert!(
        archive_entry_matches_rom(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &entries[0],
            &crc_only,
        )
        .await
        .unwrap()
    );

    // Deterministic tie-break when two identically hashed subfolder entries exist
    let resolved_b = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &crc_only,
        Some("b"),
    )
    .await
    .unwrap();
    assert_eq!(resolved_b.0, "b/prog.rom");
    let resolved_lex = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &crc_only,
        Some("unmatched"),
    )
    .await
    .unwrap();
    assert_eq!(resolved_lex.0, "a/prog.rom");

    // hash_file_multi: fast path when no hashes requested + full single-pass hash
    let file_path = env.tmp_directory.join("sample.bin");
    std::fs::write(&file_path, payload_a).unwrap();
    let none_hashes = hash_file_multi(&file_path, &env.progress_bar, false, false, false)
        .await
        .unwrap();
    assert_eq!(none_hashes.size, payload_a.len() as u64);
    assert!(none_hashes.crc.is_none());
    assert!(none_hashes.md5.is_none());
    assert!(none_hashes.sha1.is_none());

    let (expected_size, expected_crc, expected_md5, expected_sha1) = rom_hashes(payload_a);
    let all_hashes = hash_file_multi(&file_path, &env.progress_bar, true, true, true)
        .await
        .unwrap();
    assert_eq!(all_hashes.size, expected_size as u64);
    assert_eq!(all_hashes.crc.as_deref(), Some(expected_crc.as_str()));
    assert_eq!(all_hashes.md5.as_deref(), Some(expected_md5.as_str()));
    assert_eq!(all_hashes.sha1.as_deref(), Some(expected_sha1.as_str()));

    // Empty-slice guard in find_games_by_ids
    assert!(
        crate::database::find_games_by_ids(&mut env.connection, &[])
            .await
            .is_empty()
    );
}
