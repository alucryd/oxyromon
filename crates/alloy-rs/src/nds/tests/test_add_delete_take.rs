use super::*;

#[test]
fn files_are_added_deleted_and_taken_from_another_card() {
    let base = card(1, FILES, 0xFF, false);
    let other = card(0, &[("jp/b.bin", &[7; 0x222])], 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("z"), [8; 0x30]).unwrap();
    let ops = "[[ops]]\ntake = \"data/jp/b.bin\"\nfrom = 1\nto = \"data/b.bin\"\n\
               [[ops]]\nadd = \"data/new/Z.bin\"\nfile = \"z\"\n\
               [[ops]]\ntake = \"data/snd/jp/Voice.sdat\"\nfrom = 0\nto = \"data/snd/en/voice.sdat\"\n\
               [[ops]]\ndelete = \"data/snd/jp/\"\n\
               [[ops]]\ndelete = \"data/_c.bin\"";
    let out = build(&[&base, &other], ops, Some(dir.path())).unwrap();
    let mut want = files(&base);
    want.insert("data/b.bin".into(), vec![7; 0x222]);
    want.insert("data/new/Z.bin".into(), vec![8; 0x30]);
    want.insert("data/snd/en/voice.sdat".into(), vec![4; 0x1000]);
    want.remove("data/snd/jp/Voice.sdat");
    want.remove("data/_c.bin");
    assert_eq!(files(&out), want);
    // the FNT a card of these files would have
    let fresh: Vec<(&str, &[u8])> = want
        .iter()
        .filter_map(|(path, bytes)| Some((path.strip_prefix("data/")?, bytes.as_slice())))
        .collect();
    assert_eq!(fnt_of(&out), fnt_of(&card(1, &fresh, 0xFF, false)));
    // the taken voice shares the data the deleted one had
    let card = read(&out);
    assert_eq!(
        card.tree.files["data/snd/en/voice.sdat"],
        read(&base).tree.files["data/snd/jp/Voice.sdat"]
    );
}
