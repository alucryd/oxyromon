//! A PS Vita game card's dump, in each of the shapes its dumpers write,
//! comes back byte for byte, cut by its exFAT so that its files' chunks are
//! those the same files make anywhere else.

// They write the OREs they read
#![cfg(feature = "write")]

use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use ore_rs::{Options, Reader, StoreOptions};
use sha1::Sha1;
use tempfile::TempDir;
use test_support::vita;

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The identity `view` gives under `algo`.
fn identity(reader: &Reader, view: &str, algo: &str) -> Option<Vec<u8>> {
    reader
        .identity()
        .find(|&(v, a, _)| a == algo && v == view)
        .map(|(_, _, value)| value.to_vec())
}

#[test]
fn each_dump_comes_back_byte_for_byte() {
    let dir = TempDir::new().unwrap();
    let card = vita::card();
    for (name, dump) in [
        ("blackfin.psv", vita::blackfin(&card.img)),
        ("img.img", card.img.clone()),
        ("psv.psv", vita::psv(&card.img, b"PSV\0")),
        ("vci.vci", vita::psv(&card.img, b"VCI\0")),
    ] {
        let input = write(dir.path(), name, &dump);
        let ore = dir.path().join(format!("{name}.ore"));
        ore_rs::compress(&input, &ore, &Options::default(), &[], &mut |_| {}).unwrap();

        let mut reader = Reader::open(&ore).unwrap();
        assert_eq!(reader.platform(), "vita", "{name}");
        assert_eq!(reader.file_name(), Some(name), "comes back under its name");
        assert_eq!(reader.size(), dump.len() as u64, "{name}");
        // across a file's start, within one, and across the image's end
        for (at, len) in [
            (0x8000 + 64 * 512 + 5 * 32768 - 10, 100),
            (100, 7),
            (dump.len() - 600, 600),
        ] {
            let mut buf = vec![0; len];
            reader.read_at(at as u64, &mut buf).unwrap();
            assert!(buf == dump[at..at + len], "{name} at {at}");
        }
        let back = dir.path().join(format!("{name}.back"));
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        assert!(std::fs::read(&back).unwrap() == dump, "{name} differs");

        // the dump is known by its hashes, and a dump with a header by its
        // image's too, as the PSVgameSD DAT lists it
        assert_eq!(
            identity(&reader, "logical", "sha-1").unwrap(),
            Sha1::digest(&dump).to_vec(),
            "{name}"
        );
        let image = identity(&reader, "image", "md5");
        if name.starts_with("psv") || name.starts_with("vci") {
            assert_eq!(image.unwrap(), Md5::digest(&card.img).to_vec(), "{name}");
        } else {
            assert!(image.is_none(), "{name}");
        }
    }
}

#[test]
fn a_file_chunks_on_the_card_as_on_its_own() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("library");
    let store = root.join(".ore-store");
    std::fs::create_dir_all(&root).unwrap();
    ore_rs::create_store(&store, &StoreOptions::default()).unwrap();
    let options = Options::default();
    let card = vita::card();

    // a card, then one of its files alone, taken whole as a ROM is
    let dump = write(dir.path(), "card.psv", &vita::blackfin(&card.img));
    let card_ore = root.join("card.ore");
    ore_rs::compress_to_store(&dump, &card_ore, &store, &options, &[], &mut |_| {}).unwrap();
    let (_, eboot) = card
        .files
        .iter()
        .find(|(path, _)| path.ends_with("eboot.bin"))
        .unwrap();
    assert!(eboot.len() > 2 * (8 << 10), "a file of several chunks");
    let file = write(dir.path(), "eboot.bin", eboot);
    let file_ore = root.join("eboot.ore");
    let file_options = Options {
        platform: Some("gb"),
        ..Options::default()
    };
    ore_rs::compress_to_store(&file, &file_ore, &store, &file_options, &[], &mut |_| {}).unwrap();

    // then the file's chunks are all the card's: it owns none
    let sizes = Reader::open(&file_ore).unwrap().sizes();
    let own_file = std::fs::metadata(&file_ore).unwrap().len();
    assert_eq!(sizes.own, own_file, "{sizes:?}");
    // and two dumps of the card share all but what differs
    let psv = write(dir.path(), "card2.psv", &vita::psv(&card.img, b"PSV\0"));
    let psv_ore = root.join("card2.ore");
    ore_rs::compress_to_store(&psv, &psv_ore, &store, &options, &[], &mut |_| {}).unwrap();
    let sizes = Reader::open(&psv_ore).unwrap().sizes();
    assert!(sizes.own < sizes.standalone / 4, "{sizes:?}");
}
