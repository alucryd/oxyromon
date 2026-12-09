use super::*;
use crate::test_support::{TestEnv, rom_hashes};
use std::io::Write;

/// ArchiveRomfile hashes a Zstandard ZIP member and checks it against every
/// hash its ROM lists, with no temporary directory to extract into.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let payload = b"zstd streamed rom payload for ArchiveRomfile check and hash".repeat(16);
    let (size, crc, md5, sha1) = rom_hashes(&payload);
    let size = size as u64;

    let zip_path = env.rom_directory.join("streamed.zip");
    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "game.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Zstd),
            )
            .unwrap();
        writer.write_all(&payload).unwrap();
        writer
            .start_file(
                "empty.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer.finish().unwrap();
    }

    // Point TMP_DIRECTORY at a regular file so any attempt to create a temp
    // directory inside it fails immediately.
    let not_a_dir = env.tmp_directory.join("not_a_dir");
    std::fs::write(&not_a_dir, b"blocker").unwrap();
    set_directory(&mut env.connection, "TMP_DIRECTORY", &not_a_dir, None).await;

    let archive_romfile = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&zip_path).unwrap(),
        path: "game.rom".to_string(),
        archive_type: ArchiveType::Zip,
        size,
        crc: crc.clone(),
    };

    assert_eq!(
        archive_romfile
            .get_hash_and_size(
                &mut env.connection,
                &env.progress_bar,
                1,
                1,
                &HashAlgorithm::Sha1
            )
            .await
            .unwrap(),
        (sha1.clone(), size)
    );
    assert_eq!(
        archive_romfile
            .get_hash_and_size(
                &mut env.connection,
                &env.progress_bar,
                1,
                1,
                &HashAlgorithm::Md5
            )
            .await
            .unwrap(),
        (md5.clone(), size)
    );

    // Empty self.crc bypasses the header fast path and streams CRC32 with zero temp files
    let unparsed_crc = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&zip_path).unwrap(),
        path: "game.rom".to_string(),
        archive_type: ArchiveType::Zip,
        size,
        crc: String::new(),
    };
    assert_eq!(
        unparsed_crc
            .get_hash_and_size(
                &mut env.connection,
                &env.progress_bar,
                1,
                1,
                &HashAlgorithm::Crc
            )
            .await
            .unwrap(),
        (crc.clone(), size)
    );

    // 0-byte ROM also streams cleanly with zero temp files
    let empty_archive_romfile = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&zip_path).unwrap(),
        path: "empty.rom".to_string(),
        archive_type: ArchiveType::Zip,
        size: 0,
        crc: String::new(),
    };
    let (e_size, e_crc, _, _) = rom_hashes(b"");
    assert_eq!(
        empty_archive_romfile
            .get_hash_and_size(
                &mut env.connection,
                &env.progress_bar,
                1,
                1,
                &HashAlgorithm::Crc
            )
            .await
            .unwrap(),
        (e_crc, e_size as u64)
    );
    let empty_rom = make_rom("empty.rom", b"");
    empty_archive_romfile
        .check(&mut env.connection, &env.progress_bar, &None, &[&empty_rom])
        .await
        .unwrap();

    // Missing entry errors clearly
    let missing_entry = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&zip_path).unwrap(),
        path: "nonexistent.rom".to_string(),
        archive_type: ArchiveType::Zip,
        size: 0,
        crc: String::new(),
    };
    assert!(
        missing_entry
            .get_hash_and_size(
                &mut env.connection,
                &env.progress_bar,
                1,
                1,
                &HashAlgorithm::Sha1
            )
            .await
            .is_err()
    );

    // Full check + single-hash + mismatch cases
    let rom = make_rom("game.rom", &payload);
    archive_romfile
        .check(&mut env.connection, &env.progress_bar, &None, &[&rom])
        .await
        .unwrap();

    let mut crc_only = make_rom("game.rom", &payload);
    crc_only.md5 = None;
    crc_only.sha1 = None;
    archive_romfile
        .check(&mut env.connection, &env.progress_bar, &None, &[&crc_only])
        .await
        .unwrap();

    let mut sha1_only = make_rom("game.rom", &payload);
    sha1_only.crc = None;
    sha1_only.md5 = None;
    archive_romfile
        .check(&mut env.connection, &env.progress_bar, &None, &[&sha1_only])
        .await
        .unwrap();

    let mut bad_sha1 = make_rom("game.rom", &payload);
    bad_sha1.sha1 = Some("0".repeat(40));
    assert!(
        archive_romfile
            .check(&mut env.connection, &env.progress_bar, &None, &[&bad_sha1])
            .await
            .is_err()
    );

    let mut bad_md5 = make_rom("game.rom", &payload);
    bad_md5.md5 = Some("0".repeat(32));
    assert!(
        archive_romfile
            .check(&mut env.connection, &env.progress_bar, &None, &[&bad_md5])
            .await
            .is_err()
    );

    let mut bad_size = make_rom("game.rom", &payload);
    bad_size.size += 1;
    assert!(
        archive_romfile
            .check(&mut env.connection, &env.progress_bar, &None, &[&bad_size])
            .await
            .is_err()
    );

    let mut no_hashes = rom;
    no_hashes.crc = None;
    no_hashes.md5 = None;
    no_hashes.sha1 = None;
    assert!(
        archive_romfile
            .check(&mut env.connection, &env.progress_bar, &None, &[&no_hashes])
            .await
            .is_err()
    );
    assert!(
        archive_romfile
            .check(&mut env.connection, &env.progress_bar, &None, &[])
            .await
            .is_err()
    );
}
