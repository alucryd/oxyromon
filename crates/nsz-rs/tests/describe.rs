//! `describe` on synthetic NSPs, and on the NSZ of one.

use nsz_rs::describe::{Kind, Title, describe};
use nsz_rs::format::nacp::Language;
use nsz_rs::pipeline::{Compression, compress_nsp};
use test_support::switch::{self, ADD_ON_CONTENT, APPLICATION, PATCH, keys, nsp};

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
        },
    );
    let titles = describe(&path, &keys()).unwrap();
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
        },
    );
    let other = nsz_rs::keys::Keys::from_str(
        &switch::KEYS.replace("header_key = 00", "header_key = ff"),
        false,
    )
    .unwrap();
    assert!(describe(&path, &other).is_err());
}
