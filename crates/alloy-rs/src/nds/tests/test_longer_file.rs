use super::*;

#[test]
fn a_longer_file_moves_what_follows_onto_512_bytes() {
    let img = card(2, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("voice"), [6; 0x1234]).unwrap();
    let ops = "[[ops]]\nreplace = \"data/snd/en/voice.sdat\"\nfile = \"voice\"";
    let out = build(&[&img], ops, Some(dir.path())).unwrap();
    let mut want = files(&img);
    want.insert("data/snd/en/voice.sdat".into(), vec![6; 0x1234]);
    assert_eq!(files(&out), want);
    let card = read(&out);
    assert!(card.regions[1..].iter().all(|r| r.start % 0x200 == 0));
    assert_eq!(card.len, img.len() as u64);
    // the file data before its place is where it was; the FAT before it
    // is not, as it places the files after
    let Data::Input { offset, .. } = read(&img).tree.files["data/snd/en/voice.sdat"] else {
        unreachable!()
    };
    let banner = card.region(Role::Banner).unwrap();
    let from = (banner.start + banner.len) as usize;
    assert_eq!(out[from..offset as usize], img[from..offset as usize]);
    let (header, fat) = (
        card.header.len(),
        card.region(Role::Fat).unwrap().start as usize,
    );
    assert_eq!(out[header..fat], img[header..fat]);
}
