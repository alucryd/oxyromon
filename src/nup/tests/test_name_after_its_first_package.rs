use super::*;
use ::test_support::nup::{Package as Fixture, STANDALONE_UPDATE, UPDATE};

#[test]
fn test() {
    // a container without a base is named after its first package
    let mut update =
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x10000).meta(0x0005, b"Game".to_vec());
    update.flags = STANDALONE_UPDATE;
    let (name, _, serial, version) = game_name(&packages(&[update])).unwrap();
    assert_eq!(name, "Game [0400000000010800]");
    assert_eq!(serial, "0400000000010800");
    assert_eq!(version, None);
}
