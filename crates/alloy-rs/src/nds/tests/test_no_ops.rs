use super::*;

#[test]
fn compiling_without_ops_gives_the_card_back() {
    for fill in [0xFF, 0] {
        let img = card(3, FILES, fill, false);
        assert_eq!(build(&[&img], "", None).unwrap(), img);
    }
    let twl = card(0, FILES, 0xFF, true);
    assert_eq!(build(&[&twl], "", None).unwrap(), twl);
    // a trimmed card stays trimmed
    let full = card(1, FILES, 0xFF, false);
    let trimmed = full[..le32(&full, 0x80) as usize].to_vec();
    assert_eq!(build(&[&trimmed], "", None).unwrap(), trimmed);
    // ARM7 overlays, and every banner version
    for banner in [1, 2, 3, 0x103] {
        let img = card_with(2, 2, banner, FILES, 0xFF, false);
        assert_eq!(build(&[&img], "", None).unwrap(), img);
    }
    let img = card_with(1, 2, 0x103, FILES, 0xFF, false);
    let read = files(&img);
    assert_eq!(read[OVERLAYS7].len(), 2 * 32);
    assert_eq!(read["overlay/overlay_0002.bin"], vec![2; 0x82]);
}
