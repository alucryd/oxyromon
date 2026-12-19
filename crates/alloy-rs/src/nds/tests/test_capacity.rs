use super::*;

#[test]
fn a_card_that_outgrows_its_capacity_doubles_it() {
    let img = card(0, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("big"), vec![9; img.len()]).unwrap();
    let out = build(
        &[&img],
        "[[ops]]\nadd = \"data/big\"\nfile = \"big\"",
        Some(dir.path()),
    )
    .unwrap();
    assert_eq!(out[0x14], img[0x14] + 1);
    assert_eq!(out.len(), 2 * img.len());
    assert_eq!(files(&out)["data/big"], vec![9; img.len()]);
}
