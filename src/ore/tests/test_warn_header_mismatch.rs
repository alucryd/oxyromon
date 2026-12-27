use super::*;
use crate::test_support::RecordingTerm;

/// Of a set's ROMs, only the one whose header is not its system's is told.
#[test]
fn test() {
    // given
    let directory = tempfile::tempdir().unwrap();
    let mut rom = vec![0u8; 0x400];
    std::fs::write(directory.path().join("blank.md"), &rom).unwrap();
    rom[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
    std::fs::write(directory.path().join("sega.md"), &rom).unwrap();

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    warn_header_mismatch(&progress_bar, directory.path(), "md").unwrap();
    let (other_progress_bar, other_term) = RecordingTerm::progress_bar();
    warn_header_mismatch(&other_progress_bar, directory.path(), "nes").unwrap();

    // then
    let contents = term.contents();
    assert!(
        contents.contains("\"blank.md\" has no md header"),
        "{contents}"
    );
    assert!(!contents.contains("sega.md"), "{contents}");
    // a system whose header is not checked
    assert!(!other_term.contents().contains("header"));
}
