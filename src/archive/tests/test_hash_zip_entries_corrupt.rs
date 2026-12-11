use super::*;
use crate::test_support::write_zip;
use tempfile::TempDir;

/// A Stored or Zstandard member whose data is corrupt, and a truncated
/// archive, fail to hash rather than return digests.
#[tokio::test]
async fn test() {
    let dir = TempDir::new().unwrap();

    // Corrupt Stored payload, headers intact
    let stored_zip = dir.path().join("corrupt_stored.zip");
    let payload = b"stored payload bytes that will be corrupted in place";
    write_zip(
        &stored_zip,
        &[("bad.rom", payload)],
        CompressionMethod::Stored,
    );
    let mut bytes = std::fs::read(&stored_zip).unwrap();
    let offset = bytes
        .windows(payload.len())
        .position(|w| w == payload)
        .unwrap();
    bytes[offset] ^= 0xff;
    std::fs::write(&stored_zip, &bytes).unwrap();
    let bar = ProgressBar::new(0);
    assert!(
        hash_zip_entries(&bar, None, &stored_zip, None)
            .await
            .is_err()
    );

    // Corrupt Zstandard stream
    let zstd_zip = dir.path().join("corrupt_zstd.zip");
    let zstd_payload = b"compressible zstd payload bytes for decoder error test".repeat(64);
    write_zip(
        &zstd_zip,
        &[("zstd.rom", &zstd_payload)],
        CompressionMethod::Zstd,
    );
    let mut zbytes = std::fs::read(&zstd_zip).unwrap();
    // The local file header is 30 bytes and the name 8 ("zstd.rom"), so byte
    // 42 is inside the Zstandard frame
    zbytes[42] ^= 0xff;
    std::fs::write(&zstd_zip, &zbytes).unwrap();
    assert!(hash_zip_entries(&bar, None, &zstd_zip, None).await.is_err());

    // Truncated ZIP
    let trunc_zip = dir.path().join("truncated.zip");
    std::fs::write(&trunc_zip, &bytes[..bytes.len() / 2]).unwrap();
    assert!(
        hash_zip_entries(&bar, None, &trunc_zip, None)
            .await
            .is_err()
    );
}
