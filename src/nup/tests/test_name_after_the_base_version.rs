use super::*;
use ::test_support::nup::{BASE, Package as Fixture};

#[test]
fn test() {
    // without updates, the base's display version names the game
    let packages = packages(&[Fixture::new(BASE, 1, 0)
        .meta(0x0005, b"Game".to_vec())
        .meta(0x0004, b"2.0.0".to_vec())]);
    let (name, description, _, _) = game_name(&packages).unwrap();
    assert_eq!(name, "Game [0000000000000001] (v2.0.0)");
    assert_eq!(description, name);
}
