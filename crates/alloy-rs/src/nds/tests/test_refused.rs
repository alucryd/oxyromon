use super::*;

#[test]
fn what_v1_can_t_build_is_refused() {
    let img = card(1, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("x"), b"x").unwrap();
    for ops in [
        "[[ops]]\ndelete = \"arm9.bin\"",
        "[[ops]]\ndelete = \"overlay/overlay_0000.bin\"",
        "[[ops]]\nadd = \"extra.bin\"\nfile = \"x\"",
        "[[ops]]\nadd = \"y7.bin\"\nfile = \"x\"",
        "[[ops]]\nadd = \"overlay/overlay_0001.bin\"\nfile = \"x\"",
    ] {
        assert!(
            matches!(
                build(&[&img], ops, Some(dir.path())),
                Err(Error::Unsupported(_))
            ),
            "{ops}"
        );
    }
    let twl = card(0, FILES, 0xFF, true);
    let ops = "[[ops]]\nreplace = \"data/b.bin\"\nfile = \"x\"";
    assert!(matches!(
        build(&[&twl], ops, Some(dir.path())),
        Err(Error::Unsupported(_))
    ));
    let mut bad = img.clone();
    bad[0] ^= 1;
    assert!(matches!(
        build(&[&bad], "", None),
        Err(Error::BadMagic { .. })
    ));
    // a capacity past what a shift can hold, and a card without a FAT
    let resign = |mut img: Vec<u8>| {
        let crc = test_support::nds::crc16(&img[..0x15E]);
        img[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        img
    };
    let mut huge = img.clone();
    huge[0x14] = 0x40;
    assert!(matches!(
        build(&[&resign(huge)], "", None),
        Err(Error::Corrupt(_))
    ));
    let mut no_fat = img.clone();
    no_fat[0x4C..0x50].fill(0);
    assert!(matches!(
        build(&[&resign(no_fat)], "", None),
        Err(Error::Unsupported(_))
    ));
}
