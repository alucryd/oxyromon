use super::*;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32, write_zip};
use zip::CompressionMethod;

/// Same-name, same-CRC members of a ZIP are told apart by MD5 and SHA1
/// streamed from the archive, with no temporary directory to extract into.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x1357_9BDF;
    let parent_data = with_target_crc32(b"parent-streamed-", target_crc);
    let clone_data = with_target_crc32(b"cloneA-streamed-", target_crc);

    let zip_path = env.rom_directory.join("merged.zip");
    write_zip(
        &zip_path,
        &[
            ("prog.rom", &parent_data),
            ("clone_a/prog.rom", &clone_data),
        ],
        CompressionMethod::Zstd,
    );
    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let parent_rom = make_rom("prog.rom", &parent_data);
    let clone_rom = make_rom("prog.rom", &clone_data);

    // A regular file as TMP_DIRECTORY fails any temporary directory created
    let not_a_dir = env.tmp_directory.join("not_a_dir");
    std::fs::write(&not_a_dir, b"blocker").unwrap();
    set_directory(&mut env.connection, "TMP_DIRECTORY", &not_a_dir, None).await;

    // No game name to rank by: only the clone's hashes pick its member
    let resolved_clone = resolve_rom_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &clone_rom,
        None,
    )
    .await
    .unwrap();
    assert_eq!(resolved_clone.0, "clone_a/prog.rom");

    assert!(
        !archive_entry_matches_rom(
            &mut env.connection,
            &env.progress_bar,
            &zip_path,
            &resolved_clone,
            &parent_rom,
        )
        .await
        .unwrap()
    );

    // Only the requested digests come back, as from an extracted file
    let md5_only = hash_archive_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &resolved_clone,
        false,
        true,
        false,
        None,
    )
    .await
    .unwrap();
    let (size, _, md5, _) = rom_hashes(&clone_data);
    assert_eq!(md5_only.size, size as u64);
    assert!(md5_only.crc.is_none());
    assert_eq!(md5_only.md5.as_deref(), Some(md5.as_str()));
    assert!(md5_only.sha1.is_none());
}
