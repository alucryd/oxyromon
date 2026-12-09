//! `describe` on synthetic NSPs, on the NSZ of one, and on XCIs and an XCZ.

use nsz_rs::describe::{Kind, Title, describe};
use nsz_rs::format::nacp::{Board, Language};
use nsz_rs::format::pfs0::Pfs0Reader;
use nsz_rs::pipeline::{Compression, compress_nsp};
use test_support::switch::{self, ADD_ON_CONTENT, APPLICATION, PATCH, keys, nsp, xci, xci_of};

const NAMES: &[(Language, &str)] = &[
    (Language::BritishEnglish, "Test Game: Colour"),
    (Language::Japanese, "テストゲーム"),
];

fn write(dir: &tempfile::TempDir, name: &str, title: &switch::Title) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, nsp(title)).unwrap();
    path
}

#[test]
fn application() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        &dir,
        "game.nsp",
        &switch::Title {
            title_id: 0x0100_0000_0001_0000,
            application_id: 0x0100_0000_0001_0000,
            version: 0,
            title_type: APPLICATION,
            nacp: Some((NAMES, "1.0.0")),
            languages: &[Language::BritishEnglish, Language::Japanese],
            rated: &[Board::Cero, Board::Pegi],
        },
    );
    let titles = describe(&path, &keys()).unwrap();
    let mut ratings = [None; Board::ALL.len()];
    ratings[Board::Cero as usize] = Some(0);
    ratings[Board::Pegi as usize] = Some(0);
    assert_eq!(
        titles,
        [Title {
            title_id: 0x0100_0000_0001_0000,
            application_id: 0x0100_0000_0001_0000,
            version: 0,
            kind: Kind::Application,
            names: NAMES
                .iter()
                .map(|(language, name)| (*language, name.to_string()))
                .collect(),
            languages: vec![Language::BritishEnglish, Language::Japanese],
            ratings,
            display_version: Some("1.0.0".into()),
        }]
    );
    // no American English: British English
    assert_eq!(titles[0].name(), Some("Test Game: Colour"));
}

#[test]
fn patch_and_add_on() {
    let dir = tempfile::tempdir().unwrap();
    let patch = write(
        &dir,
        "patch.nsp",
        &switch::Title {
            title_id: 0x0100_0000_0001_0800,
            application_id: 0x0100_0000_0001_0000,
            version: 0x20000,
            title_type: PATCH,
            nacp: Some((&[(Language::Japanese, "テストゲーム")], "1.0.2")),
            languages: &[],
            rated: &[],
        },
    );
    let add_on = write(
        &dir,
        "dlc.nsp",
        &switch::Title {
            title_id: 0x0100_0000_0001_1001,
            application_id: 0x0100_0000_0001_0000,
            version: 0x10000,
            title_type: ADD_ON_CONTENT,
            nacp: None,
            languages: &[],
            rated: &[],
        },
    );

    let patch = describe(&patch, &keys()).unwrap().remove(0);
    assert_eq!(patch.kind, Kind::Patch);
    assert_eq!(patch.application_id, 0x0100_0000_0001_0000);
    assert_eq!(patch.version, 0x20000);
    assert_eq!(patch.display_version.as_deref(), Some("1.0.2"));
    // no English at all: the first name it has
    assert_eq!(patch.name(), Some("テストゲーム"));

    let add_on = describe(&add_on, &keys()).unwrap().remove(0);
    assert_eq!(add_on.kind, Kind::AddOnContent);
    assert_eq!(add_on.title_id, 0x0100_0000_0001_1001);
    assert_eq!(add_on.application_id, 0x0100_0000_0001_0000);
    assert_eq!(add_on.name(), None);
}

#[test]
fn nsz_as_its_nsp() {
    let dir = tempfile::tempdir().unwrap();
    let nsp_path = write(
        &dir,
        "game.nsp",
        &switch::Title {
            title_id: 0x0100_0000_0001_0000,
            application_id: 0x0100_0000_0001_0000,
            version: 0,
            title_type: APPLICATION,
            nacp: Some((NAMES, "1.0.0")),
            languages: &[],
            rated: &[],
        },
    );
    let nsz_path = dir.path().join("game.nsz");
    let compression = Compression {
        level: 3,
        ldm: false,
        block_size_exponent: None,
    };
    compress_nsp(
        &nsp_path,
        &nsz_path,
        || Ok(keys()),
        &compression,
        false,
        &mut |_| {},
    )
    .unwrap();
    // the Program NCA was compressed
    assert!(
        std::fs::read(&nsz_path)
            .unwrap()
            .windows(4)
            .any(|w| w == b".ncz")
    );

    assert_eq!(
        describe(&nsz_path, &keys()).unwrap(),
        describe(&nsp_path, &keys()).unwrap()
    );
}

#[test]
fn xcz_as_its_nsp() {
    // an XCZ is an XCI whose secure partition holds an NSZ's members
    let dir = tempfile::tempdir().unwrap();
    let nsp_path = write(&dir, "game.nsp", &GAME);
    let nsz_path = dir.path().join("game.nsz");
    let compression = Compression {
        level: 3,
        ldm: false,
        block_size_exponent: None,
    };
    compress_nsp(
        &nsp_path,
        &nsz_path,
        || Ok(keys()),
        &compression,
        false,
        &mut |_| {},
    )
    .unwrap();
    let mut nsz = Pfs0Reader::new(std::fs::File::open(&nsz_path).unwrap()).unwrap();
    let members: Vec<(String, Vec<u8>)> = nsz
        .entries
        .clone()
        .iter()
        .map(|entry| (entry.name.clone(), nsz.read_file(entry).unwrap()))
        .collect();
    assert!(members.iter().any(|(name, _)| name.ends_with(".ncz")));
    let files: Vec<(&str, &[u8])> = members
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let xcz_path = dir.path().join("game.xcz");
    std::fs::write(&xcz_path, xci(&files, false)).unwrap();

    assert_eq!(
        describe(&xcz_path, &keys()).unwrap(),
        describe(&nsp_path, &keys()).unwrap()
    );
}

#[test]
fn wrong_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        &dir,
        "game.nsp",
        &switch::Title {
            title_id: 0x0100_0000_0001_0000,
            application_id: 0x0100_0000_0001_0000,
            version: 0,
            title_type: APPLICATION,
            nacp: Some((NAMES, "1.0.0")),
            languages: &[],
            rated: &[],
        },
    );
    let other = nsz_rs::keys::Keys::from_str(
        &switch::KEYS.replace("header_key = 00", "header_key = ff"),
        false,
    )
    .unwrap();
    assert!(describe(&path, &other).is_err());
}

const GAME: switch::Title = switch::Title {
    title_id: 0x0100_0000_0001_0000,
    application_id: 0x0100_0000_0001_0000,
    version: 0,
    title_type: APPLICATION,
    nacp: Some((NAMES, "1.0.0")),
    languages: &[],
    rated: &[],
};

#[test]
fn xci_as_its_nsp() {
    let dir = tempfile::tempdir().unwrap();
    let nsp_path = write(&dir, "game.nsp", &GAME);
    let expected = describe(&nsp_path, &keys()).unwrap();
    // with the card's key area in front or without, as dumpers differ
    for key_area in [false, true] {
        let path = dir.path().join(format!("game-{key_area}.xci"));
        std::fs::write(&path, xci_of(&[GAME], key_area)).unwrap();
        assert_eq!(
            describe(&path, &keys()).unwrap(),
            expected,
            "key area {key_area}"
        );
    }
}

#[test]
fn xci_with_its_update() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game.xci");
    let update = switch::Title {
        title_id: 0x0100_0000_0001_0800,
        application_id: 0x0100_0000_0001_0000,
        version: 0x10000,
        title_type: PATCH,
        nacp: Some((NAMES, "1.0.1")),
        languages: &[],
        rated: &[],
    };
    std::fs::write(&path, xci_of(&[GAME, update], false)).unwrap();
    let kinds: Vec<Kind> = describe(&path, &keys())
        .unwrap()
        .iter()
        .map(|title| title.kind)
        .collect();
    assert_eq!(kinds, [Kind::Application, Kind::Patch]);
}

#[test]
fn xci_without_secure_partition() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("game.xci");
    let mut bytes = xci_of(&[GAME], false);
    // rename the root's third partition, "secure"
    let at = bytes.windows(6).position(|w| w == b"secure").unwrap();
    bytes[at..at + 6].copy_from_slice(b"sekure");
    std::fs::write(&path, bytes).unwrap();
    assert!(matches!(
        describe(&path, &keys()),
        Err(nsz_rs::Error::Corrupt(message)) if message == "no secure partition"
    ));
}
