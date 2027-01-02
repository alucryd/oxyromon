//! A Switch game card's XCI and an eShop title's NSP come back byte for
//! byte, their NCAs' sections stored decrypted with the user's keys and
//! encrypted back under the keys their areas carry, and stored as they are
//! without keys.

// They write the OREs they read
#![cfg(feature = "write")]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ore_rs::{DecryptPolicy, Options, Profile, Reader, SwitchKeys};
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
#[ignore = "encodes a Switch section larger than the default reader cache in both profiles"]
fn large_romfs_table_stays_in_stream_with_the_same_files_and_image() {
    let dir = TempDir::new().unwrap();
    let mut data = vec![0; (32 << 20) + 71];
    blake3::Hasher::new().finalize_xof().fill(&mut data);
    let program = switch::hashed_program_nsp(&[("main", b"exe")], &[("sound", &data)]);
    let input = write(dir.path(), "large.nsp", &program.img);
    for (profile, tables) in [(Profile::Stream, 1), (Profile::Archive, 2)] {
        let ore = dir.path().join(format!("{profile:?}.ore"));
        let options = Options {
            profile,
            ..options(true)
        };
        let mut progress = 0;
        ore_rs::compress(&input, &ore, &options, &[], &mut |n| progress += n).unwrap();
        assert_eq!(progress, program.img.len() as u64);
        let repeat = dir.path().join("repeat.ore");
        ore_rs::compress(&input, &repeat, &options, &[], &mut |_| {}).unwrap();
        assert!(std::fs::read(&ore).unwrap() == std::fs::read(&repeat).unwrap());

        let mut reader = Reader::open(&ore).unwrap();
        // Both profiles regenerate the small ExeFS table. Only archive
        // regenerates the RomFS table ahead of its data.
        let hashes = reader
            .details()
            .areas
            .into_iter()
            .find(|a| a.kind == "sha256-ctr")
            .unwrap();
        assert_eq!(hashes.count, tables);
        let index = reader.indexed_tree().unwrap().unwrap();
        assert_eq!(index, reader.switch_tree().unwrap());
        let sound = index
            .iter()
            .find(|e| e.path.ends_with("/romfs/sound"))
            .unwrap();
        let mut file = vec![0; data.len()];
        reader.read_tree(sound, 0, &mut file).unwrap();
        assert!(file == data);

        let mut buf = vec![0; 65536];
        for (i, chunk) in program.img.chunks(buf.len()).enumerate() {
            reader
                .read_at((i * buf.len()) as u64, &mut buf[..chunk.len()])
                .unwrap();
            assert!(&buf[..chunk.len()] == chunk, "chunk {i} in {profile:?}");
        }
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

#[test]
fn headers_and_sections_switch_views_even_across_sector_boundaries() {
    let dir = TempDir::new().unwrap();
    let program = switch::program_nsp(&[("main", b"1234")], &[("a", b"words")]);
    let input = write(dir.path(), "game.nsp", &program.img);
    let (_, mut reader) = round_trip(dir.path(), &input, true);
    let nca = 0x28 + u32::from_le_bytes(program.img[8..12].try_into().unwrap()) as usize;
    for at in [nca - 5, nca + 13, nca + 509, nca + 1023, nca + 0xbff] {
        let mut buf = [0; 45];
        reader.read_at(at as u64, &mut buf).unwrap();
        assert_eq!(buf, program.img[at..at + 45]);
    }
    reader.set_decrypted(true);
    let mut plain = vec![0; program.img.len()];
    reader.read_at(0, &mut plain).unwrap();
    assert_eq!(&plain[nca + 512..nca + 516], b"NCA3");
    let (at, len) = program.files[0];
    assert_eq!(&plain[at..at + len], b"1234");
    assert_eq!(reader.switch_tree().unwrap(), reader.tree().unwrap());
    reader.set_decrypted(false);
    reader.read_at(0, &mut plain).unwrap();
    assert!(plain == program.img);
}

#[test]
fn an_unreadable_header_stays_raw_and_a_missing_section_key_keeps_files_opaque() {
    let dir = TempDir::new().unwrap();
    let program = switch::program_nsp(&[("main", b"1234")], &[("a", b"words")]);
    let input = write(dir.path(), "game.nsp", &program.img);
    for (keys, opened) in [
        (KEYS.replace("header_key = 00", "header_key = ff"), false),
        (KEYS.replace("master_key_00", "absent"), true),
    ] {
        let opts = Options {
            switch_keys: Some(SwitchKeys::parse(&keys, false).unwrap().into()),
            ..Default::default()
        };
        let ore = dir.path().join("game.ore");
        ore_rs::compress(&input, &ore, &opts, &[], &mut |_| {}).unwrap();
        let mut reader = Reader::open(&ore).unwrap();
        assert!(reader.tree().unwrap().is_empty());
        assert!(reader.switch_tree().unwrap().is_empty());
        reader.set_decrypted(true);
        let mut plain = vec![0; program.img.len()];
        reader.read_at(0, &mut plain).unwrap();
        assert_eq!(plain != program.img, opened);
        reader.set_decrypted(false);
        reader.read_at(0, &mut plain).unwrap();
        assert!(plain == program.img);
    }
}
