use super::*;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x2468_ACE0;
    let parent_data = with_target_crc32(b"parent-cached---", target_crc);
    let clone_data = with_target_crc32(b"cloneA-cached---", target_crc);

    let zip_path = env.tmp_directory.join("cached.zip");
    write_zip(
        &zip_path,
        &[
            ("prog.rom", &parent_data),
            ("clone_a/prog.rom", &clone_data),
        ],
        CompressionMethod::Deflated,
    );
    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let parent_rom = make_rom("prog.rom", &parent_data);
    let clone_rom = make_rom("prog.rom", &clone_data);

    let mut cache = ArchiveHashCache::new(true, true, true);
    let resolved_parent = resolve_rom_entry_cached(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &parent_rom,
        Some("parent"),
        Some(&mut cache),
    )
    .await
    .unwrap();
    assert_eq!(resolved_parent.0, "prog.rom");

    // Remove the archive on disk: both subsequent resolution and verification
    // must succeed strictly from the populated hash cache without re-extracting.
    std::fs::remove_file(&zip_path).unwrap();

    let resolved_clone = resolve_rom_entry_cached(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &entries,
        &clone_rom,
        Some("clone_a"),
        Some(&mut cache),
    )
    .await
    .unwrap();
    assert_eq!(resolved_clone.0, "clone_a/prog.rom");

    let cached_hashes = hash_archive_entry(
        &mut env.connection,
        &env.progress_bar,
        &zip_path,
        &resolved_clone,
        true,
        true,
        true,
        Some(&mut cache),
    )
    .await
    .unwrap();
    let (size, crc, md5, sha1) = rom_hashes(&clone_data);
    assert_eq!(cached_hashes.size, size as u64);
    assert_eq!(cached_hashes.crc.as_deref(), Some(crc.as_str()));
    assert_eq!(cached_hashes.md5.as_deref(), Some(md5.as_str()));
    assert_eq!(cached_hashes.sha1.as_deref(), Some(sha1.as_str()));

    // Partial-miss upgrade must merge digests monotonically rather than dropping earlier ones.
    let upgrade_zip = env.tmp_directory.join("upgrade.zip");
    write_zip(
        &upgrade_zip,
        &[("prog.rom", &parent_data)],
        CompressionMethod::Deflated,
    );
    let upgrade_entries = parse_archive_entries(&upgrade_zip).await.unwrap();
    let mut partial_cache = ArchiveHashCache::new(false, false, false);
    let md5_only = hash_archive_entry(
        &mut env.connection,
        &env.progress_bar,
        &upgrade_zip,
        &upgrade_entries[0],
        false,
        true,
        false,
        Some(&mut partial_cache),
    )
    .await
    .unwrap();
    assert!(md5_only.md5.is_some());
    assert!(md5_only.sha1.is_none());

    let sha1_upgrade = hash_archive_entry(
        &mut env.connection,
        &env.progress_bar,
        &upgrade_zip,
        &upgrade_entries[0],
        false,
        false,
        true,
        Some(&mut partial_cache),
    )
    .await
    .unwrap();
    assert!(sha1_upgrade.md5.is_some());
    assert!(sha1_upgrade.sha1.is_some());

    // Delete the archive: requesting both MD5 and SHA1 must hit cache without disk access.
    std::fs::remove_file(&upgrade_zip).unwrap();
    let both = hash_archive_entry(
        &mut env.connection,
        &env.progress_bar,
        &upgrade_zip,
        &upgrade_entries[0],
        false,
        true,
        true,
        Some(&mut partial_cache),
    )
    .await
    .unwrap();
    let (_, _, p_md5, p_sha1) = rom_hashes(&parent_data);
    assert_eq!(both.md5.as_deref(), Some(p_md5.as_str()));
    assert_eq!(both.sha1.as_deref(), Some(p_sha1.as_str()));
}
