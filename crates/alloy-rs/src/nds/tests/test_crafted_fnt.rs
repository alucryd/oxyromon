use super::*;

#[test]
fn a_crafted_fnt_cannot_name_a_file_twice() {
    // snd/jp, folder 3, numbered from snd/en's first file, folder 2's
    let mut img = card(0, FILES, 0xFF, false);
    let at = le32(&img, 0x40) as usize;
    img.copy_within(at + 20..at + 22, at + 28);
    assert!(matches!(
        read_card(&mut sources(&[&img], None), 0, img.len() as u64),
        Err(Error::Corrupt(_))
    ));
}
