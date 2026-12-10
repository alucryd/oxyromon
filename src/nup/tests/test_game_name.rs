use super::*;
use test_support::nup::{self, ADDON, BASE, Package as Fixture, STANDALONE_UPDATE, UPDATE};

fn packages(fixtures: &[Fixture]) -> Vec<Package> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game.nup");
    std::fs::write(&path, nup::build(fixtures, false)).unwrap();
    Nup::open(&path).unwrap().packages().to_vec()
}

#[test]
fn the_newest_updates_version_names_the_game() {
    let packages = packages(&[
        Fixture::new(BASE, 0x0400_0000_0001_0000, 0)
            .meta(0x0005, b"Game: Subtitle".to_vec())
            .meta(0x0004, b"1.0.0".to_vec()),
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x20000).meta(0x0004, b"1.2.0".to_vec()),
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x10000).meta(0x0004, b"1.1.0".to_vec()),
        Fixture::new(ADDON, 0x0400_0000_0001_1001, 0),
    ]);
    let (name, description, serial, version) = game_name(&packages).unwrap();
    assert_eq!(name, "Game - Subtitle [0400000000010000] (v1.2.0)");
    assert_eq!(
        description,
        "Game - Subtitle [0400000000010000] (v1.2.0) + Update v1.1.0 + Update v1.2.0 + DLC [0400000000011001]"
    );
    assert_eq!(serial, "0400000000010000");
    assert_eq!(version.as_deref(), Some("1.2.0"));
}

#[test]
fn the_base_version_names_a_game_without_updates() {
    let packages = packages(&[Fixture::new(BASE, 1, 0)
        .meta(0x0005, b"Game".to_vec())
        .meta(0x0004, b"2.0.0".to_vec())]);
    let (name, description, _, _) = game_name(&packages).unwrap();
    assert_eq!(name, "Game [0000000000000001] (v2.0.0)");
    assert_eq!(description, name);
}

#[test]
fn a_container_without_a_base_is_named_after_its_first_package() {
    let mut update =
        Fixture::new(UPDATE, 0x0400_0000_0001_0800, 0x10000).meta(0x0005, b"Game".to_vec());
    update.flags = STANDALONE_UPDATE;
    let (name, _, serial, version) = game_name(&packages(&[update])).unwrap();
    assert_eq!(name, "Game [0400000000010800]");
    assert_eq!(serial, "0400000000010800");
    assert_eq!(version, None);
}

#[test]
fn no_title_no_name() {
    assert!(game_name(&packages(&[Fixture::new(BASE, 1, 0)])).is_none());
}
