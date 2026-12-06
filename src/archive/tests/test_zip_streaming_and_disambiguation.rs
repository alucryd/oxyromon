use super::*;
use digest::Digest;
use md5::Md5;
use sha1::Sha1;
use std::io::Write;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn compute_hashes(data: &[u8]) -> (u64, String, String, String) {
    let crc = format!("{:08x}", crc32fast::hash(data));
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    (data.len() as u64, crc, md5, sha1)
}

/// Appends 4 bytes to `prefix` so the IEEE CRC-32 of the result equals `target_crc`.
fn with_target_crc32(prefix: &[u8], target_crc: u32) -> Vec<u8> {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }

    let mut state = !target_crc;
    let mut indices = [0u8; 4];
    for slot in indices.iter_mut().rev() {
        let top = state >> 24;
        let idx = table
            .iter()
            .position(|&entry| (entry >> 24) == top)
            .unwrap();
        *slot = idx as u8;
        state = (state ^ table[idx]) << 8;
    }

    let mut s = !crc32fast::hash(prefix);
    let mut out = prefix.to_vec();
    for idx in indices {
        let byte = (s as u8) ^ idx;
        out.push(byte);
        s = (s >> 8) ^ table[idx as usize];
    }
    assert_eq!(crc32fast::hash(&out), target_crc);
    out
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
async fn test_hash_zip_entries_zstd_and_deflate() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("mixed.zip");
    let zstd_data = b"zstd compressed arcade rom payload 0123456789abcdef".repeat(32);
    let deflate_data = b"deflate compressed arcade rom payload fedcba9876543210".repeat(24);

    {
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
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
        writer.finish().unwrap();
    }

    let all = hash_zip_entries(&zip_path).await.unwrap();
    assert_eq!(all.len(), 2);

    let (z_size, z_crc, z_md5, z_sha1) = compute_hashes(&zstd_data);
    let (d_size, d_crc, d_md5, d_sha1) = compute_hashes(&deflate_data);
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

    let subset = hash_zip_entries_by_names(&zip_path, &["clone/deflate.rom".to_string()])
        .await
        .unwrap();
    assert_eq!(subset, vec![all[1].clone()]);
}

#[tokio::test]
async fn test_hash_zip_entries_corrupt_stream_errors() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("corrupt.zip");
    let payload = b"stored payload bytes that will be corrupted in place";

    {
        let file = File::create(&zip_path).unwrap();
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

    // Corrupt a payload byte while leaving ZIP headers/central directory intact
    let mut bytes = std::fs::read(&zip_path).unwrap();
    let offset = bytes
        .windows(payload.len())
        .position(|w| w == payload)
        .unwrap();
    bytes[offset] ^= 0xff;
    std::fs::write(&zip_path, &bytes).unwrap();

    assert!(hash_zip_entries(&zip_path).await.is_err());
}

#[tokio::test]
async fn test_resolve_rom_entry_name_collision_by_crc_and_game_dir() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("merged.zip");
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

    let resolved_parent = resolve_rom_entry(&zip_path, &entries, &parent_rom, Some("parent"))
        .await
        .unwrap();
    assert_eq!(resolved_parent.0, "prog.rom");

    let resolved_clone = resolve_rom_entry(&zip_path, &entries, &clone_rom, Some("clone_a"))
        .await
        .unwrap();
    assert_eq!(resolved_clone.0, "clone_a/prog.rom");
}

#[tokio::test]
async fn test_resolve_rom_entry_same_crc_disambiguated_by_sha1() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("collision.zip");
    let target_crc = 0x1234_5678;
    let parent_data = with_target_crc32(b"parent-payload--", target_crc);
    let clone_data = with_target_crc32(b"cloneA-payload--", target_crc);
    assert_eq!(parent_data.len(), clone_data.len());
    assert_eq!(crc32fast::hash(&parent_data), crc32fast::hash(&clone_data));
    assert_ne!(parent_data, clone_data);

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

    let entries = parse_archive_entries(&zip_path).await.unwrap();
    let parent_rom = make_rom("prog.rom", &parent_data);
    let clone_rom = make_rom("prog.rom", &clone_data);

    let resolved_clone = resolve_rom_entry(&zip_path, &entries, &clone_rom, None)
        .await
        .unwrap();
    assert_eq!(resolved_clone.0, "clone_a/prog.rom");

    let resolved_parent = resolve_rom_entry(&zip_path, &entries, &parent_rom, None)
        .await
        .unwrap();
    assert_eq!(resolved_parent.0, "prog.rom");

    let mut bad_rom = clone_rom;
    bad_rom.sha1 = Some("0".repeat(40));
    assert!(
        resolve_rom_entry(&zip_path, &entries, &bad_rom, Some("clone_a"))
            .await
            .is_err()
    );
}
