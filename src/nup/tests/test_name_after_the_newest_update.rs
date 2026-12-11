use super::*;
use ::test_support::nup::{ADDON, BASE, Package as Fixture, UPDATE};

#[test]
fn test() {
    // the newest update recording a display version names the game
    let packages = packages(&[
        Fixture::new(BASE, 0x0400_0000_0001_0000, 0)
            .meta(0x0005, b"Game: Subtitle".to_vec())
            .meta(0x0004, b"1.0.0".to_vec()),
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x30000),
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x20000).meta(0x0004, b"1.2.0".to_vec()),
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x10000).meta(0x0004, b"1.1.0".to_vec()),
        Fixture::new(ADDON, 0x0400_0000_0001_1001, 0),
    ]);
    let (name, description, serial, version) = game_name(&packages).unwrap();
    assert_eq!(name, "Game - Subtitle [0400000000010000] (v1.2.0)");
    assert_eq!(
        description,
        "Game - Subtitle [0400000000010000] (v1.2.0) + Update v1.1.0 + Update v1.2.0 + Update 196608 + DLC [0400000000011001]"
    );
    assert_eq!(serial, "0400000000010000");
    assert_eq!(version.as_deref(), Some("1.2.0"));
}
