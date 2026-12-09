use super::*;
use crate::test_support::{TestEnv, with_target_crc32, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let zip_path = env.tmp_directory.join("edge_cases.zip");
    let non_empty = b"non-empty-payload";

    write_zip(
        &zip_path,
        &[("rom.bin", non_empty), ("clone_empty/rom.bin", b"")],
        CompressionMethod::Deflated,
    );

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
    write_zip(
        &nocrc_zip,
        &[("prog.rom", &a_data), ("clone_b/prog.rom", &b_data)],
        CompressionMethod::Deflated,
    );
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
