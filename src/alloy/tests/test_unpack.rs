use super::*;
use std::io::Write;

/// A recipe ZIP of `Undub.toml` and `Undub/voice.bin`, 900 bytes of
/// payload, and a symlink entry `Undub/link` when `link` is set.
fn archive(path: &Path, link: bool) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("Undub.toml", options).unwrap();
    zip.write_all(b"version = 1\n").unwrap();
    zip.start_file("Undub/voice.bin", options).unwrap();
    zip.write_all(&[2; 900]).unwrap();
    if link {
        zip.add_symlink("Undub/link", "/etc/passwd", options)
            .unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn test() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("upload.zip");
    let total = 12 + 900;
    archive(&path, false);
    // up to the limit, every byte extracted
    let out = dir.path().join("exact");
    let recipe = payload::unpack_within(&path, &out, total, 2).unwrap();
    assert_eq!(recipe, out.join("Undub.toml"));
    assert_eq!(
        std::fs::read(out.join("Undub/voice.bin")).unwrap(),
        [2; 900]
    );
    // a byte past it, refused rather than cut short
    let error = payload::unpack_within(&path, &dir.path().join("over"), total - 1, 2).unwrap_err();
    assert!(error.to_string().contains("exceeds"), "{error}");
    // an entry more than allowed, refused before any is extracted
    let out = dir.path().join("many");
    let error = payload::unpack_within(&path, &out, total, 1).unwrap_err();
    assert!(error.to_string().contains("entries"), "{error}");
    assert!(!out.exists());
}

#[test]
fn symlink() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("upload.zip");
    archive(&path, true);
    let out = dir.path().join("out");
    let error = payload::unpack(&path, &out).unwrap_err();
    assert!(
        error.to_string().contains("Unsafe recipe ZIP entry"),
        "{error}"
    );
    assert!(!out.join("Undub/link").exists());
}
