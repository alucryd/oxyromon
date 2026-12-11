use super::*;
use ::test_support::nup::{BASE, Package as Fixture};

#[test]
fn test() {
    // without a title name, the game is named after its file
    assert!(game_name(&packages(&[Fixture::new(BASE, 1, 0)])).is_none());
}
