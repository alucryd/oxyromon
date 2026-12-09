use super::*;
use crate::test_support::TestEnv;
use std::io::Write;
use tempfile::TempDir;

fn compute_hashes(data: &[u8]) -> (u64, String, String, String) {
    let crc = format!("{:08x}", crc32fast::hash(data));
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    (data.len() as u64, crc, md5, sha1)
}

fn make_rom(name: &str, data: &[u8]) -> Rom {
    let (size, crc, md5, sha1) = compute_hashes(data);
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
async fn test_hash_zip_entries_zstd_deflate_stored_multichunk_and_subset() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("mixed.zip");
    // >128 KiB payloads to exercise multi-chunk incremental hashing past the 64 KiB buffer
    let zstd_data: Vec<u8> = (0..150_000u32)
        .map(|i| (i.wrapping_mul(31) ^ (i >> 5)) as u8)
        .collect();
    let deflate_data: Vec<u8> = (0..140_000u32)
        .map(|i| (i.wrapping_mul(17) ^ (i >> 3)) as u8)
        .collect();
    let stored_data = b"stored rom payload";

    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .add_directory("clone/", SimpleFileOptions::default())
            .unwrap();
        writer
            .start_file(
                "zstd.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Zstd),
            )
            .unwrap();
        writer.write_all(&zstd_data).unwrap();
        writer
            .start_file(
                "clone/deflate.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .unwrap();
        writer.write_all(&deflate_data).unwrap();
        writer
            .start_file(
                "stored.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(stored_data).unwrap();
        writer
            .start_file(
                "empty.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer.finish().unwrap();
    }

    let all = hash_zip_entries(&zip_path, None).await.unwrap();
    assert_eq!(all.len(), 4);

    let (z_size, z_crc, z_md5, z_sha1) = compute_hashes(&zstd_data);
    let (d_size, d_crc, d_md5, d_sha1) = compute_hashes(&deflate_data);
    let (s_size, s_crc, s_md5, s_sha1) = compute_hashes(stored_data);
    let (e_size, e_crc, e_md5, e_sha1) = compute_hashes(b"");

    assert_eq!(
        all[0],
        ZipEntryHash {
            path: "zstd.rom".to_string(),
            size: z_size,
            crc: z_crc,
            md5: z_md5,
            sha1: z_sha1,
        }
    );
    assert_eq!(
        all[1],
        ZipEntryHash {
            path: "clone/deflate.rom".to_string(),
            size: d_size,
            crc: d_crc,
            md5: d_md5,
            sha1: d_sha1,
        }
    );
    assert_eq!(
        all[2],
        ZipEntryHash {
            path: "stored.rom".to_string(),
            size: s_size,
            crc: s_crc,
            md5: s_md5,
            sha1: s_sha1,
        }
    );
    assert_eq!(
        all[3],
        ZipEntryHash {
            path: "empty.rom".to_string(),
            size: e_size,
            crc: e_crc,
            md5: e_md5,
            sha1: e_sha1,
        }
    );

    // Subset filter returns results in archive order, once per name, omitting
    // absent names and dirs
    let subset = hash_zip_entries(
        &zip_path,
        Some(&[
            "empty.rom",
            "missing.rom",
            "clone/",
            "clone/deflate.rom",
            "empty.rom",
        ]),
    )
    .await
    .unwrap();
    assert_eq!(subset, vec![all[1].clone(), all[3].clone()]);
}

#[tokio::test]
async fn test_hash_zip_entries_corrupt_stored_zstd_and_truncated_error() {
    let dir = TempDir::new().unwrap();

    // 1. Corrupt Stored payload (headers intact)
    let stored_zip = dir.path().join("corrupt_stored.zip");
    let payload = b"stored payload bytes that will be corrupted in place";
    {
        let file = File::create(&stored_zip).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "bad.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(payload).unwrap();
        writer.finish().unwrap();
    }
    let mut bytes = std::fs::read(&stored_zip).unwrap();
    let offset = bytes
        .windows(payload.len())
        .position(|w| w == payload)
        .unwrap();
    bytes[offset] ^= 0xff;
    std::fs::write(&stored_zip, &bytes).unwrap();
    assert!(hash_zip_entries(&stored_zip, None).await.is_err());

    // 2. Corrupt Zstd compressed stream
    let zstd_zip = dir.path().join("corrupt_zstd.zip");
    let zstd_payload = b"compressible zstd payload bytes for decoder error test".repeat(64);
    {
        let file = File::create(&zstd_zip).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "zstd.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Zstd),
            )
            .unwrap();
        writer.write_all(&zstd_payload).unwrap();
        writer.finish().unwrap();
    }
    let mut zbytes = std::fs::read(&zstd_zip).unwrap();
    // Local file header is 30 bytes + 8-byte filename ("zstd.rom") -> flip a byte inside zstd frame
    zbytes[42] ^= 0xff;
    std::fs::write(&zstd_zip, &zbytes).unwrap();
    assert!(hash_zip_entries(&zstd_zip, None).await.is_err());

    // 3. Truncated ZIP
    let trunc_zip = dir.path().join("truncated.zip");
    std::fs::write(&trunc_zip, &bytes[..bytes.len() / 2]).unwrap();
    assert!(hash_zip_entries(&trunc_zip, None).await.is_err());
}

#[tokio::test]
async fn test_archive_romfile_streams_zstd_zip_without_temp_files() {
    let mut env = TestEnv::new().await;
    let payload = b"zstd streamed rom payload for ArchiveRomfile check and hash".repeat(16);
    let (size, crc, md5, sha1) = compute_hashes(&payload);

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
    let (e_size, e_crc, _, _) = compute_hashes(b"");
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
        (e_crc, e_size)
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

#[tokio::test]
async fn test_archive_romfile_headered_zip_falls_back_to_header_check() {
    let mut env = TestEnv::new().await;
    let body = b"unheadered-rom-payload-bytes";
    let mut headered = vec![0xAA; 16];
    headered.extend_from_slice(body);

    let zip_path = env.rom_directory.join("headered.zip");
    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "game.nes",
                SimpleFileOptions::default().compression_method(CompressionMethod::Zstd),
            )
            .unwrap();
        writer.write_all(&headered).unwrap();
        writer.finish().unwrap();
    }

    let (hdr_size, hdr_crc, _, _) = compute_hashes(&headered);
    let archive_romfile = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&zip_path).unwrap(),
        path: "game.nes".to_string(),
        archive_type: ArchiveType::Zip,
        size: hdr_size,
        crc: hdr_crc,
    };
    let header = Some(Header {
        id: 1,
        name: "Test Header".to_string(),
        version: "1".to_string(),
        size: 16,
        system_id: 1,
    });
    let rom = make_rom("game.nes", body);
    archive_romfile
        .check(&mut env.connection, &env.progress_bar, &header, &[&rom])
        .await
        .unwrap();
}
