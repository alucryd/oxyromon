use super::*;

#[test]
fn the_arm9_size_leaves_its_footer_out() {
    let img = card(1, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    let mut arm9 = vec![0xA9; 0x400];
    arm9.extend_from_slice(&FOOTER);
    arm9.extend_from_slice(&[0; 8]);
    std::fs::write(dir.path().join("arm9"), &arm9).unwrap();
    let out = build(
        &[&img],
        "[[ops]]\nreplace = \"arm9.bin\"\nfile = \"arm9\"",
        Some(dir.path()),
    )
    .unwrap();
    assert_eq!(le32(&out, 0x2C), 0x400);
    assert_eq!(files(&out)[ARM9], arm9);
    // one without a footer declares all of itself
    std::fs::write(dir.path().join("arm9"), [0xA9; 0x400]).unwrap();
    let out = build(
        &[&img],
        "[[ops]]\nreplace = \"arm9.bin\"\nfile = \"arm9\"",
        Some(dir.path()),
    )
    .unwrap();
    assert_eq!(le32(&out, 0x2C), 0x400);
    assert_eq!(files(&out)[ARM9], [0xA9; 0x400]);
}
