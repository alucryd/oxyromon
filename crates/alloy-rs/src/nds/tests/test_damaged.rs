use super::*;

#[test]
fn a_damaged_card_is_refused() {
    let img = card(0, FILES, 0xFF, false);
    let twl = card(0, FILES, 0xFF, true);
    let fat = le32(&img, 0x48) as usize;
    let past = (img.len() as u32 + 1).to_le_bytes();
    for (img, at, bytes, message) in [
        // the first file ends before it starts
        (&img, fat, &[0xFF; 4][..], "FAT entry 0"),
        (&img, fat + 4, &past, "FAT entry 0"),
        (&img, 0x4C, &[7], "FNT or FAT size"),
        // the DS area ends inside the card's regions, or past the image
        (&img, 0x80, &[0; 4], "regions overlap"),
        (&img, 0x80, &past, "the DS area past the image"),
        (&twl, 0x210, &[0; 4], "the DSi area"),
    ] {
        let mut img = img.clone();
        img[at..at + bytes.len()].copy_from_slice(bytes);
        let crc = crc16(&img[..HEADER_CRC]);
        img[HEADER_CRC..HEADER_CRC + 2].copy_from_slice(&crc.to_le_bytes());
        let error = read_card(&mut sources(&[&img], None), 0, img.len() as u64)
            .err()
            .unwrap_or_else(|| panic!("{message}: accepted"))
            .to_string();
        assert!(error.contains(message), "{message}: {error}");
    }
}
