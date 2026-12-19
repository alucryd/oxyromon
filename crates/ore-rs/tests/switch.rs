//! A Switch game card's XCI and an eShop title's NSP come back byte for
//! byte, their NCAs' sections stored decrypted with the user's keys and
//! encrypted back under the keys their areas carry, and stored as they are
//! without keys.

// They write the OREs they read
#![cfg(feature = "write")]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ore_rs::{DecryptPolicy, Options, Reader, SwitchKeys};
use sha1::{Digest, Sha1};
use tempfile::TempDir;
use test_support::switch::{self, APPLICATION, KEYS, XCI_PADDING, nsp, xci_of};

const NAMES: &[(test_support::switch::Language, &str)] =
    &[(test_support::switch::Language::AmericanEnglish, "Test Game")];

const GAME: switch::Title = switch::Title {
    title_id: 0x0100_0000_0001_0000,
    application_id: 0x0100_0000_0001_0000,
    version: 0,
    title_type: APPLICATION,
    nacp: Some((NAMES, "1.0.0")),
    languages: &[],
    rated: &[],
};

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn options(keys: bool) -> Options {
    Options {
        switch_keys: keys.then(|| Arc::new(SwitchKeys::parse(KEYS, false).unwrap())),
        ..Options::default()
    }
}

/// `input` written as an ORE with or without keys, checked to come back
/// byte for byte, and its reader.
fn round_trip(dir: &Path, input: &Path, keys: bool) -> (PathBuf, Reader) {
    let ore = input.with_extension(format!("{keys}.ore"));
    ore_rs::compress(input, &ore, &options(keys), &[], &mut |_| {}).unwrap();
    let back = dir.join("back");
    ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
    assert!(
        std::fs::read(&back).unwrap() == std::fs::read(input).unwrap(),
        "{} differs, keys {keys}",
        input.display()
    );
    std::fs::remove_file(&back).unwrap();
    let reader = Reader::open(&ore).unwrap();
    (ore, reader)
}

#[test]
fn a_card_comes_back_byte_for_byte_with_keys_and_without() {
    let dir = TempDir::new().unwrap();
    for key_area in [false, true] {
        let card = xci_of(&[GAME], key_area);
        let input = write(dir.path(), &format!("game-{key_area}.xci"), &card);
        for keys in [true, false] {
            let (_, reader) = round_trip(dir.path(), &input, keys);
            assert_eq!(reader.platform(), "switch");
            assert_eq!(reader.file_name(), input.file_name().unwrap().to_str());
            assert!(!reader.is_folder());
            assert_eq!(
                reader.decrypt_policy(),
                Some(match keys {
                    true => DecryptPolicy::StoredDecrypted,
                    false => DecryptPolicy::StoredEncrypted,
                })
            );
            // a DAT of trimmed dumps matches it under its trimmed view
            let trimmed = reader
                .identity()
                .find(|&(view, algo, _)| view == "trimmed" && algo == "sha-1")
                .map(|(_, _, value)| value.to_vec());
            let expected = Sha1::digest(&card[..card.len() - XCI_PADDING]).to_vec();
            assert_eq!(trimmed, Some(expected), "key area {key_area}");
        }
    }
}

#[test]
fn an_nsp_comes_back_as_one_file() {
    let dir = TempDir::new().unwrap();
    let input = write(dir.path(), "game.nsp", &nsp(&GAME));
    for keys in [true, false] {
        let (_, reader) = round_trip(dir.path(), &input, keys);
        assert_eq!(reader.platform(), "switch");
        assert_eq!(reader.file_name(), Some("game.nsp"));
        assert!(!reader.is_folder());
        assert!(reader.ticket().is_none());
    }
}

#[test]
fn decrypted_sections_compress_where_encrypted_ones_do_not() {
    let dir = TempDir::new().unwrap();
    // the program NCA's plaintext repeats, its ciphertext does not
    let input = write(dir.path(), "game.xci", &xci_of(&[GAME], false));
    let (with, _) = round_trip(dir.path(), &input, true);
    let (without, _) = round_trip(dir.path(), &input, false);
    let size = |path: &Path| std::fs::metadata(path).unwrap().len();
    assert!(
        size(&with) < size(&without),
        "{} decrypted, {} not",
        size(&with),
        size(&without)
    );
}

#[test]
fn wrong_keys_cost_size_never_bytes() {
    let dir = TempDir::new().unwrap();
    let input = write(dir.path(), "game.nsp", &nsp(&GAME));
    let ore = dir.path().join("game.ore");
    let wrong = SwitchKeys::parse(
        &KEYS.replace("master_key_00 = f3", "master_key_00 = 03"),
        false,
    )
    .unwrap();
    let options = Options {
        switch_keys: Some(Arc::new(wrong)),
        ..Options::default()
    };
    ore_rs::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
    let back = dir.path().join("back.nsp");
    ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
    assert!(std::fs::read(&back).unwrap() == std::fs::read(&input).unwrap());
}

#[test]
fn a_program_cut_at_its_files_comes_back_byte_for_byte() {
    let dir = TempDir::new().unwrap();
    let bytes = |len: usize, seed: u8| -> Vec<u8> {
        (0..len)
            .map(|i| (i as u8).wrapping_mul(31) ^ seed)
            .collect()
    };
    let program = switch::program_nsp(
        &[("main", &bytes(0x1234, 1)), ("main.npdm", &bytes(0x81, 2))],
        &[("a.bin", &bytes(0x2345, 3)), ("b.bin", &bytes(0x10001, 4))],
    );
    let input = write(dir.path(), "program.nsp", &program.img);
    for keys in [true, false] {
        round_trip(dir.path(), &input, keys);
    }
}
