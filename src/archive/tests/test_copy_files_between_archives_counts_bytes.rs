use super::*;
use std::io::Write;
use tempfile::TempDir;

/// A copy counts exactly the directory sizes of the entries it moves, packed
/// or not, and renames on the way in.
#[tokio::test]
async fn test() {
    let dir = TempDir::new().unwrap();
    let source = dir.path().join("source.zip");
    let first: Vec<u8> = (0..150_000u32)
        .map(|i| (i.wrapping_mul(31) ^ (i >> 5)) as u8)
        .collect();
    let second = b"stored payload".to_vec();

    {
        let file = File::create(&source).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "one.rom",
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .unwrap();
        writer.write_all(&first).unwrap();
        writer
            .start_file("two.rom", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&second).unwrap();
        writer.finish().unwrap();
    }

    let destination = dir.path().join("destination.zip");
    let bar = ProgressBar::new(0);
    copy_files_between_archives(
        &bar,
        &source,
        &destination,
        &["one.rom", "two.rom"],
        &["renamed.rom", "two.rom"],
    )
    .await
    .unwrap();

    // the bar counted exactly the two entries' directory sizes
    assert_eq!(bar.position(), (first.len() + second.len()) as u64);
    // both landed, the first under its new name
    let mut copied = open_zip(&destination).unwrap();
    assert_eq!(
        copied.by_name("renamed.rom").unwrap().size(),
        first.len() as u64
    );
    assert_eq!(
        copied.by_name("two.rom").unwrap().size(),
        second.len() as u64
    );
}
