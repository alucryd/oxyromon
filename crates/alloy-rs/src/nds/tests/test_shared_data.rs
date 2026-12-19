use super::*;

#[test]
fn files_with_the_same_data_share_it() {
    let img = card(0, FILES, 0xFF, false);
    let ops = "[[ops]]\ntake = \"data/b.bin\"\nfrom = 0\nto = \"data/copy.bin\"";
    let out = build(&[&img], ops, None).unwrap();
    let card = read(&out);
    assert_eq!(
        card.tree.files["data/b.bin"],
        card.tree.files["data/copy.bin"]
    );
    assert_eq!(card.used, read(&img).used);
}
