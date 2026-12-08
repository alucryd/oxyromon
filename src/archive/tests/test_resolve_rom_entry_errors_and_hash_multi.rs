use super::*;
use crate::test_support::{TestEnv, rom_hashes, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let payload_a = b"edge-case-payload-alpha";
    let payload_b = b"edge-case-payload-bravo";
    let zip_path = env.tmp_directory.join("edges.zip");
    write_zip(
        &zip_path,
        &[
            ("a/prog.rom", payload_a),
            ("b/prog.rom", payload_a),
            ("c/other.rom", payload_b),
        ],
        CompressionMethod::Deflated,
    );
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
