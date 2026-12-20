//! A 3DS game card comes back byte for byte, cut by its file systems so
//! that its files' chunks are those the same files make anywhere else, and
//! its RomFS's level 2 hashes recomputed rather than stored.

// They write the OREs they read
#![cfg(feature = "write")]

use std::path::{Path, PathBuf};

use ore_rs::{CtrKeys, Options, Reader, StoreOptions};
use sha1::{Digest, Sha1};
use tempfile::TempDir;
use test_support::{ctr, ctr_title};

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// `len` bytes of noise, which neither dedups nor compresses.
fn noise(len: usize, mut state: u64) -> Vec<u8> {
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 56) as u8
        })
        .collect()
}

fn card(first: Vec<u8>) -> ctr::Card {
    ctr::card(
        &[(".code", noise(0x5000, 1)), ("icon", noise(0x36C0, 2))],
        &[("a.bin", first), ("b.bin", noise(300 << 10, 4))],
    )
}

#[test]
fn a_card_comes_back_byte_for_byte_its_level_2_recomputed() {
    let dir = TempDir::new().unwrap();
    let card = card(noise(0x2345, 3));
    let input = write(dir.path(), "Game (Europe).3ds", &card.img);
    let ore = dir.path().join("game.ore");
    ore_rs::compress(&input, &ore, &Options::default(), &[], &mut |_| {}).unwrap();

    let mut reader = Reader::open(&ore).unwrap();
    assert_eq!(reader.platform(), "3ds");
    assert_eq!(reader.file_name(), Some("Game (Europe).3ds"));
    let (level2, len) = card.level2;
    // within a hash, across hashes, across level 2's end
    for (at, n) in [(level2 + 3, 5), (level2 + 30, 70), (level2 + len - 10, 600)] {
        let mut buf = vec![0; n];
        reader.read_at(at as u64, &mut buf).unwrap();
        assert!(buf == card.img[at..at + n], "at {at:#x}");
    }
    // read in order, in reads that end within blocks: level 2 then comes
    // from the hashes the reads of level 3 made
    let mut reader = Reader::open(&ore).unwrap();
    let mut read = vec![0; card.img.len()];
    for (i, buf) in read.chunks_mut(1000).enumerate() {
        reader.read_at(i as u64 * 1000, buf).unwrap();
    }
    assert!(read == card.img);
    let back = dir.path().join("back.3ds");
    ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
    assert!(std::fs::read(&back).unwrap() == card.img);
    let sha1 = reader
        .identity()
        .find(|&(view, algo, _)| view == "logical" && algo == "sha-1")
        .map(|(_, _, value)| value.to_vec());
    assert_eq!(sha1.unwrap(), Sha1::digest(&card.img).to_vec());
}

#[test]
fn a_file_chunks_alike_on_two_cards() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("library");
    let store = root.join(".ore-store");
    std::fs::create_dir_all(&root).unwrap();
    ore_rs::create_store(&store, &StoreOptions::default()).unwrap();
    // the same files but the first, longer on the second card: every
    // file after it is shifted
    for (name, first) in [("a.3ds", noise(0x2345, 3)), ("b.3ds", noise(0x9876, 5))] {
        let input = write(dir.path(), name, &card(first).img);
        let ore = root.join(name.replace("3ds", "ore"));
        ore_rs::compress_to_store(&input, &ore, &store, &Options::default(), &[], &mut |_| {})
            .unwrap();
    }
    // the second owns its first file and next to nothing else
    let sizes = Reader::open(&root.join("b.ore")).unwrap().sizes();
    assert!(sizes.own < sizes.standalone / 4, "{sizes:?}");
}

/// Every file in `dir`, with its contents, sorted by name.
fn folder(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&path).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// The synthetic eShop title's folder in `dir`, and an ORE of it written
/// with `keys`: its size.
fn eshop(dir: &Path, keys: Option<&str>, name: &str) -> (PathBuf, PathBuf, u64) {
    eshop_with(dir, keys, name, |_| {})
}

/// An edit to an NCCH header.
type Edit = fn(&mut [u8]);

/// [`eshop`], `edit` applied to the first content's NCCH header.
fn eshop_with(dir: &Path, keys: Option<&str>, name: &str, edit: Edit) -> (PathBuf, PathBuf, u64) {
    let cdn = dir.join(name);
    std::fs::create_dir(&cdn).unwrap();
    ctr_title::title_with(&cdn, edit);
    let options = Options {
        ctr_keys: keys.map(|keys| std::sync::Arc::new(CtrKeys::parse(keys).unwrap())),
        ..Options::default()
    };
    let ore = dir.join(format!("{name}.ore"));
    ore_rs::compress(&cdn, &ore, &options, &[], &mut |_| {}).unwrap();
    let size = std::fs::metadata(&ore).unwrap().len();
    (cdn, ore, size)
}

#[test]
fn an_eshop_title_is_stored_decrypted_and_comes_back_as_its_folder() {
    let dir = TempDir::new().unwrap();
    let (cdn, ore, decrypted) = eshop(dir.path(), Some(ctr_title::KEYS), "Title");
    let reader = Reader::open(&ore).unwrap();
    assert!(reader.is_title());
    assert_eq!(reader.platform(), "3ds");
    // Each file's hashes, the ticket's among them, as a DAT would list them
    for (name, _) in folder(&cdn) {
        assert!(
            reader
                .identity()
                .any(|(view, algo, _)| view == name && algo == "sha-1")
        );
    }
    let back = dir.path().join("back");
    ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
    assert!(folder(&back) == folder(&cdn));

    // Its contents compress once both layers are off, and are noise until
    let (_, _, kept) = eshop(dir.path(), None, "Kept");
    assert!(decrypted * 3 < kept, "{decrypted} decrypted, {kept} kept");
}

#[test]
fn dat_names_preserve_content_ids_and_the_ticket_counts_only_towards_input() {
    let dir = TempDir::new().unwrap();
    let (cdn, _, encrypted) = eshop(dir.path(), None, "Title");
    let original = folder(&cdn);
    let total: u64 = original.iter().map(|(_, bytes)| bytes.len() as u64).sum();
    let ticket = cdn.join("cetk").metadata().unwrap().len();
    for (first, second) in [("00000001", "00000000"), ("game.bin", "manual.bin")] {
        let options = Options {
            ctr_keys: Some(std::sync::Arc::new(
                CtrKeys::parse(ctr_title::KEYS).unwrap(),
            )),
            ctr_names: Some(
                [
                    ("00000000".into(), first.into()),
                    ("00000001".into(), second.into()),
                ]
                .into(),
            ),
            ..Options::default()
        };
        let ore = dir.path().join(format!("{first}.ore"));
        let mut progress = 0;
        let stats = ore_rs::compress(&cdn, &ore, &options, &[], &mut |n| progress += n).unwrap();
        assert_eq!(progress, total);
        assert_eq!(stats.input_size, total);
        assert_eq!(Reader::open(&ore).unwrap().size(), total - ticket);
        assert!(stats.output_size * 3 < encrypted);
        let back = dir.path().join(first);
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        let mut expected = original.clone();
        for (name, _) in &mut expected {
            if let Some(restored) = options.ctr_names.as_ref().unwrap().get(name) {
                *name = restored.clone();
            }
        }
        expected.sort();
        assert!(folder(&back) == expected);
    }
    assert!(folder(&cdn) == original);
}

#[test]
fn conflicting_dat_names_cannot_replace_contents_or_the_ticket() {
    let dir = TempDir::new().unwrap();
    let cdn = dir.path().join("Title");
    std::fs::create_dir(&cdn).unwrap();
    ctr_title::title(&cdn);
    let ore = dir.path().join("Title.ore");
    for name in ["00000001", "cetk", "../outside"] {
        let options = Options {
            ctr_names: Some([("00000000".into(), name.into())].into()),
            ..Options::default()
        };
        assert!(ore_rs::compress(&cdn, &ore, &options, &[], &mut |_| {}).is_err());
        assert!(!ore.exists());
    }
}

#[test]
fn an_eshop_title_whose_ncch_keys_are_wrong_keeps_that_layer() {
    let dir = TempDir::new().unwrap();
    let (_, _, right) = eshop(dir.path(), Some(ctr_title::KEYS), "Right");
    // The first content's secondary keyslot wrong: its hashes do not check
    // out, so its NCCH stays encrypted under the chain taken off
    let wrong = ctr_title::KEYS.replace(
        "slot0x25KeyX=25252525252525252525252525252525",
        "slot0x25KeyX=52525252525252525252525252525252",
    );
    let (cdn, ore, size) = eshop(dir.path(), Some(&wrong), "Wrong");
    assert!(size > right * 2, "{size} with a wrong key, {right} right");
    // Removing only the CDN layer exposes the original encrypted NCCH.
    let mut reader = Reader::open(&ore).unwrap();
    reader.set_decrypted(true);
    let mut header = [0; 0x200];
    let (_, start, _) = reader
        .files()
        .unwrap()
        .into_iter()
        .find(|(name, _, _)| name == "00000000")
        .unwrap();
    reader.read_at(start, &mut header).unwrap();
    assert_eq!(&header[0x100..0x104], b"NCCH");
    assert_eq!(header[0x18f] & 4, 0);
    let back = dir.path().join("back");
    ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
    assert!(folder(&back) == folder(&cdn));
}

#[test]
fn an_eshop_title_whose_ncch_is_unsupported_or_malformed_keeps_that_layer() {
    let dir = TempDir::new().unwrap();
    let (_, _, right) = eshop(dir.path(), Some(ctr_title::KEYS), "Right");
    let edits: [(&str, Edit); 5] = [
        ("Version 3", |header| header[0x112] = 3),
        ("Keyslot", |header| header[0x18B] = 0x7F),
        // A hash range must fit its own region, even inside the content.
        ("ExeFS hash", |header| {
            header[0x1A8..0x1AC].copy_from_slice(&0x40u32.to_le_bytes())
        }),
        ("RomFS hash", |header| header[0x1B4..0x1B8].fill(0)),
        // its ExeFS past the content's end
        ("ExeFS", |header| {
            header[0x1A0..0x1A4].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes())
        }),
    ];
    for (name, edit) in edits {
        let (cdn, ore, size) = eshop_with(dir.path(), Some(ctr_title::KEYS), name, edit);
        assert!(size > right * 2, "{name}: {size}, {right} decrypted");
        let back = dir.path().join(format!("{name} back"));
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        assert!(folder(&back) == folder(&cdn), "{name}");
    }
}

/// [`eshop_with`], `edit` applied before the NCCH is encrypted.
fn eshop_encrypted_with(dir: &Path, keys: &str, name: &str, edit: Edit) -> (PathBuf, PathBuf, u64) {
    let cdn = dir.join(name);
    std::fs::create_dir(&cdn).unwrap();
    ctr_title::title_encrypted_with(&cdn, edit);
    let options = Options {
        ctr_keys: Some(std::sync::Arc::new(CtrKeys::parse(keys).unwrap())),
        ..Options::default()
    };
    let ore = dir.join(format!("{name}.ore"));
    ore_rs::compress(&cdn, &ore, &options, &[], &mut |_| {}).unwrap();
    let size = std::fs::metadata(&ore).unwrap().len();
    (cdn, ore, size)
}

#[test]
fn a_seeded_fixed_key_or_version_1_ncch_is_stored_decrypted() {
    let dir = TempDir::new().unwrap();
    let (_, _, right) = eshop(dir.path(), Some(ctr_title::KEYS), "Right");
    let keys = format!("{}{}", ctr_title::KEYS, ctr_title::SEED_LINE);
    let edits: [(&str, Edit); 4] = [
        ("Seed", ctr_title::seeded),
        ("Seed on 0x2C", |header| {
            header[0x18B] = 0;
            ctr_title::seeded(header)
        }),
        ("Fixed", |header| header[0x18F] |= 0x01),
        ("Version 1", |header| header[0x112] = 1),
    ];
    for (name, edit) in edits {
        let (cdn, ore, size) = eshop_encrypted_with(dir.path(), &keys, name, edit);
        assert!(size * 2 < right * 3, "{name}: {size}, {right} decrypted");
        let back = dir.path().join(format!("{name} back"));
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        assert!(folder(&back) == folder(&cdn), "{name}");
    }

    // without the seed, with a wrong one, or under a system title's fixed
    // key, the NCCH stays encrypted
    let wrong = format!(
        "{}{}",
        ctr_title::KEYS,
        ctr_title::SEED_LINE.replace("5E5E", "A5A5")
    );
    let kept: [(&str, &str, Edit); 3] = [
        ("No seed", ctr_title::KEYS, ctr_title::seeded),
        ("Wrong seed", &wrong, ctr_title::seeded),
        ("System", &keys, |header| {
            header[0x18F] |= 0x01;
            header[0x11C] |= 0x10;
        }),
    ];
    for (name, keys, edit) in kept {
        let (cdn, ore, size) = eshop_encrypted_with(dir.path(), keys, name, edit);
        assert!(size > right * 2, "{name}: {size}, {right} decrypted");
        let back = dir.path().join(format!("{name} back"));
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        assert!(folder(&back) == folder(&cdn), "{name}");
    }
}

#[test]
fn an_eshop_title_without_its_ticket_is_kept_as_it_is() {
    let dir = TempDir::new().unwrap();
    let cdn = dir.path().join("Title");
    std::fs::create_dir(&cdn).unwrap();
    ctr_title::title(&cdn);
    std::fs::remove_file(cdn.join("cetk")).unwrap();
    let options = Options {
        ctr_keys: Some(std::sync::Arc::new(
            CtrKeys::parse(ctr_title::KEYS).unwrap(),
        )),
        ..Options::default()
    };
    let ore = dir.path().join("Title.ore");
    ore_rs::compress(&cdn, &ore, &options, &[], &mut |_| {}).unwrap();
    let back = dir.path().join("back");
    ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
    assert!(folder(&back) == folder(&cdn));
}

#[test]
fn an_encrypted_card_is_stored_decrypted_given_its_keys() {
    let dir = TempDir::new().unwrap();
    let plain = card(noise(0x2345, 3)).img;
    let encrypted = ctr_title::encrypt_card(&plain);
    let plain = write(dir.path(), "plain.3ds", &plain);
    let input = write(dir.path(), "encrypted.3ds", &encrypted);
    let wrong = ctr_title::KEYS.replace(
        "slot0x25KeyX=25252525252525252525252525252525",
        "slot0x25KeyX=52525252525252525252525252525252",
    );
    // with its keys its files are the plaintext card's chunks; without
    // them, or with a wrong one, which its hashes catch, it is its own
    for (i, (keys, shared)) in [
        (Some(ctr_title::KEYS), true),
        (None, false),
        (Some(&*wrong), false),
    ]
    .into_iter()
    .enumerate()
    {
        let root = dir.path().join(format!("library{i}"));
        let store = root.join(".ore-store");
        std::fs::create_dir_all(&root).unwrap();
        ore_rs::create_store(&store, &StoreOptions::default()).unwrap();
        let options = Options::default();
        ore_rs::compress_to_store(
            &plain,
            &root.join("plain.ore"),
            &store,
            &options,
            &[],
            &mut |_| {},
        )
        .unwrap();
        let options = Options {
            ctr_keys: keys.map(|keys| std::sync::Arc::new(CtrKeys::parse(keys).unwrap())),
            ..Options::default()
        };
        let ore = root.join("encrypted.ore");
        ore_rs::compress_to_store(&input, &ore, &store, &options, &[], &mut |_| {}).unwrap();
        let mut reader = Reader::open(&ore).unwrap();
        let sizes = reader.sizes();
        assert_eq!(
            sizes.own < sizes.standalone / 4,
            shared,
            "{keys:?}: {sizes:?}"
        );
        let plain_sizes = Reader::open(&root.join("plain.ore")).unwrap().sizes();
        assert_eq!(plain_sizes.own < plain_sizes.standalone / 4, shared);
        let tree = reader.indexed_tree().unwrap();
        assert_eq!(tree.is_some(), shared);
        if let Some(tree) = tree {
            for (path, expected) in [
                ("exefs/.code", noise(0x5000, 1)),
                ("exefs/icon", noise(0x36C0, 2)),
                ("romfs/a.bin", noise(0x2345, 3)),
                ("romfs/b.bin", noise(300 << 10, 4)),
            ] {
                let entry = tree.iter().find(|e| e.path == path).unwrap();
                assert_eq!(entry.size, expected.len() as u64);
                let mut bytes = vec![0; expected.len() - 7];
                reader.read_tree(entry, 7, &mut bytes).unwrap();
                assert!(bytes == expected[7..], "{path}");
            }
        }
        // in reads that end anywhere, across the layers' blocks
        let mut read = vec![0; encrypted.len()];
        for (i, buf) in read.chunks_mut(1000).enumerate() {
            reader.read_at(i as u64 * 1000, buf).unwrap();
        }
        assert!(read == encrypted, "{keys:?}");
        if !shared {
            reader.set_decrypted(true);
            reader.read_at(0, &mut read).unwrap();
            assert!(read == encrypted);
        }
        let back = dir.path().join("back.3ds");
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        assert!(std::fs::read(&back).unwrap() == encrypted, "{keys:?}");
    }
}

#[test]
fn card_views_share_romfs_hashes_and_keep_the_original_identity() {
    let dir = TempDir::new().unwrap();
    let card = card(noise(0x2345, 3));
    let (plain, encrypted) = ctr_title::card_pair(&card.img);
    let input = write(dir.path(), "game.3ds", &encrypted);
    let ore = dir.path().join("game.ore");
    let options = Options {
        ctr_keys: Some(CtrKeys::parse(ctr_title::KEYS).unwrap().into()),
        ..Default::default()
    };
    ore_rs::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
    let mut reader = Reader::open(&ore).unwrap();
    reader.set_decrypted(true);
    let mut clone = reader.try_clone().unwrap();
    let (l2, len) = card.level2;
    // Cold reads across the flag and both ends of a regenerated table.
    for (at, n) in [(ctr::PARTITION + 0x18f, 1), (l2 - 7, len + 32)] {
        let mut bytes = vec![0; n];
        clone.read_at(at as u64, &mut bytes).unwrap();
        assert_eq!(bytes, plain[at..at + n]);
    }
    let sha1 = Sha1::digest(&encrypted);
    assert!(
        reader
            .identity()
            .any(|(view, algo, hash)| view == "logical" && algo == "sha-1" && hash == &sha1[..])
    );
    let mut bytes = vec![0; encrypted.len()];
    for (decrypted, expected) in [(false, &encrypted), (true, &plain), (false, &encrypted)] {
        reader.set_decrypted(decrypted);
        reader.read_at(0, &mut bytes).unwrap();
        assert!(bytes == *expected, "decrypted={decrypted}");
    }
}

#[test]
fn title_view_exposes_only_the_layers_that_were_decrypted() {
    let dir = TempDir::new().unwrap();
    let cdn = dir.path().join("title");
    std::fs::create_dir(&cdn).unwrap();
    let mut expected = ctr_title::title(&cdn);
    for ncch in &mut expected {
        ncch[0x18f] |= 4;
    }
    let ore = dir.path().join("title.ore");
    let options = Options {
        ctr_keys: Some(CtrKeys::parse(ctr_title::KEYS).unwrap().into()),
        ..Default::default()
    };
    ore_rs::compress(&cdn, &ore, &options, &[], &mut |_| {}).unwrap();
    let mut reader = Reader::open(&ore).unwrap();
    for (name, start, len) in reader.files().unwrap() {
        let original = std::fs::read(cdn.join(&name)).unwrap();
        let plain = match name.as_str() {
            "00000000" => &expected[0],
            "00000001" => &expected[1],
            _ => &original,
        };
        let mut bytes = vec![0; len as usize];
        for (decrypted, want) in [(false, &original), (true, plain), (false, &original)] {
            reader.set_decrypted(decrypted);
            for (i, chunk) in bytes.chunks_mut(397).enumerate() {
                reader.read_at(start + i as u64 * 397, chunk).unwrap();
            }
            assert!(bytes == *want, "{name} decrypted={decrypted}");
        }
    }
}
