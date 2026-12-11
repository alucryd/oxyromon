use super::*;
use crate::test_support::rom_hashes;
use std::io::Write;
use tempfile::TempDir;

fn expected(path: &str, data: &[u8]) -> ZipEntryHash {
    let (size, crc, md5, sha1) = rom_hashes(data);
    ZipEntryHash {
        path: path.to_string(),
        size: size as u64,
        crc,
        md5,
        sha1,
    }
}

/// Stored, Deflate and Zstandard members, two of them longer than the 64 KiB
/// read buffer and one empty, are hashed in archive order with directories
/// skipped, and a subset of names returns those members once each.
#[tokio::test]
async fn test() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("mixed.zip");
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

    let bar = ProgressBar::new(0);
    let all = hash_zip_entries(&bar, None, &zip_path, None).await.unwrap();
    assert_eq!(
        all,
        vec![
            expected("zstd.rom", &zstd_data),
            expected("clone/deflate.rom", &deflate_data),
            expected("stored.rom", stored_data),
            expected("empty.rom", b""),
        ]
    );

    // A subset comes back in archive order, once per name, without the
    // absent names and the directory
    let subset = hash_zip_entries(
        &bar,
        None,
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
    // the bar counted the decompressed bytes of exactly those members
    assert_eq!(bar.position(), all[1].size + all[3].size);
}
