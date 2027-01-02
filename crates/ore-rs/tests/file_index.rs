//! Indexed files as the alloy builders and the original games see them.
#![cfg(feature = "write")]

use alloy::layout::Sources;
use alloy::tree::Data;
use ore_rs::{Options, Reader, SwitchKeys};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use test_support::{ctr, nds, switch};

fn encode(dir: &Path, name: &str, img: &[u8], options: &Options) -> Reader {
    let path = dir.join(name);
    let ore = path.with_extension("ore");
    std::fs::write(&path, img).unwrap();
    let stats = ore_rs::compress(&path, &ore, options, &[], &mut |_| {}).unwrap();
    assert_eq!(std::fs::metadata(&ore).unwrap().len(), stats.output_size);
    let mut reader = Reader::open(&ore).unwrap();
    let mut back = vec![0; img.len()];
    reader.read_at(0, &mut back).unwrap();
    assert!(back == img);
    reader
}

fn files(reader: &mut Reader) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in reader.tree().unwrap().into_iter().filter(|e| !e.dir) {
        let mut bytes = vec![0; entry.size as usize];
        reader.read_tree(&entry, 0, &mut bytes).unwrap();
        for start in [0, 1, 7, 31, bytes.len() / 2, bytes.len().saturating_sub(1)] {
            if start > bytes.len() {
                continue;
            }
            let mut range = vec![0; 19.min(bytes.len() - start)];
            reader.read_tree(&entry, start as u64, &mut range).unwrap();
            assert_eq!(range, bytes[start..start + range.len()]);
        }
        assert!(reader.read_tree(&entry, entry.size, &mut [0]).is_err());
        assert!(files.insert(entry.path, bytes).is_none());
    }
    files
}

fn compare(platform: &'static str, img: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let dir = tempfile::tempdir().unwrap();
    let mut reader = encode(
        dir.path(),
        &format!("card.{platform}"),
        img,
        &Options {
            platform: Some(platform),
            ..Default::default()
        },
    );
    let mut src = Sources {
        inputs: vec![Box::new(Cursor::new(img))],
        payload: None,
    };
    let size = img.len() as u64;
    let native = match platform {
        "3ds" => alloy::ctr::read_card(&mut src, 0, size).unwrap().tree,
        _ => alloy::nds::read_card(&mut src, 0, size).unwrap().tree,
    };
    let indexed = files(&mut reader);
    assert_eq!(
        indexed.keys().collect::<Vec<_>>(),
        native.files.keys().collect::<Vec<_>>()
    );
    for (name, data) in native.files {
        let Data::Input { offset, len, .. } = data else {
            panic!()
        };
        assert!(
            indexed[&name] == img[offset as usize..(offset + len) as usize],
            "{name}"
        );
    }
    indexed
}

#[test]
fn ds_lookup_and_diff_match_alloy_paths() {
    let card = |a: &[u8]| {
        nds::card_with(
            2,
            1,
            1,
            &[("a", a), ("sound/b", b"unchanged"), ("empty", b"")],
            0xff,
            false,
        )
    };
    let first = compare("nds", &card(b"first"));
    let next = compare("nds", &card(b"a longer file"));
    let changed: Vec<_> = next
        .iter()
        .filter(|(k, v)| first.get(*k) != Some(*v))
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(changed, ["data/a"]);
}

#[test]
fn exefs_and_romfs_match_the_alloy_builder() {
    let img = ctr::card(
        &[(".code", vec![42; 5000])],
        &[("声.bin", vec![9; 333]), ("empty", vec![])],
    )
    .img;
    compare("3ds", &img);
}

#[test]
fn switch_tree_survives_attachment_and_detachment() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let main: Vec<u8> = (0..10000).map(|i| i as u8).collect();
    let program = switch::program_nsp(
        &[("a", b"xyz"), ("main", &main)],
        &[("audio/en/sound", b"words"), ("empty", b"")],
    );
    let mut opaque = encode(root, "opaque.nsp", &program.img, &Options::default());
    assert!(opaque.tree().unwrap().is_empty());
    let options = Options {
        switch_keys: Some(SwitchKeys::parse(switch::KEYS, false).unwrap().into()),
        ..Default::default()
    };
    let mut reader = encode(root, "game.nsp", &program.img, &options);
    assert_eq!(
        reader.switch_tree().unwrap(),
        reader.indexed_tree().unwrap().unwrap()
    );
    let expected = BTreeMap::from([
        ("exefs/a", b"xyz".to_vec()),
        ("exefs/main", main),
        ("romfs/audio/en/sound", b"words".to_vec()),
        ("romfs/empty", vec![]),
    ])
    .into_iter()
    .map(|(name, data)| (format!("00112233445566778899aabbccddeeff.nca/{name}"), data))
    .collect();
    assert_eq!(files(&mut reader), expected);
    let store = root.join(".ore-store");
    ore_rs::create_store(&store, &Default::default()).unwrap();
    let thin = root.join("thin.ore");
    let standalone = root.join("standalone.ore");
    ore_rs::attach(&root.join("game.ore"), &thin, &store, &options, &mut |_| {}).unwrap();
    ore_rs::detach(&thin, &standalone, &options, &mut |_| {}).unwrap();
    for path in [thin, standalone] {
        let mut reader = Reader::open(&path).unwrap();
        assert_eq!(
            reader.switch_tree().unwrap(),
            reader.indexed_tree().unwrap().unwrap()
        );
        assert_eq!(files(&mut reader), expected);
        let mut back = vec![0; program.img.len()];
        reader.read_at(0, &mut back).unwrap();
        assert!(back == program.img);
    }
}

#[test]
#[ignore = "large synthetic Switch listing benchmark"]
fn list_one_hundred_thousand_files() {
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<_> = (0..100_000).map(|i| format!("clip{i:06}.bin")).collect();
    let entries: Vec<_> = names
        .iter()
        .map(|n| (n.as_str(), b"x".as_slice()))
        .collect();
    let program = switch::program_nsp(&entries, &[("sound", b"data")]);
    let options = Options {
        switch_keys: Some(SwitchKeys::parse(switch::KEYS, false).unwrap().into()),
        ..Default::default()
    };
    let mut reader = encode(dir.path(), "many.nsp", &program.img, &options);
    let bytes = std::fs::read(dir.path().join("many.ore")).unwrap();
    let get = |i| u64::from_be_bytes(bytes[i..i + 8].try_into().unwrap()) as usize;
    let start = get(48) + get(56);
    let plain = u32::from_be_bytes(bytes[start + 4..start + 8].try_into().unwrap());
    let now = Instant::now();
    let entries = reader.indexed_tree().unwrap().unwrap();
    let elapsed = now.elapsed();
    assert_eq!(entries.len(), 100_004);
    assert_eq!(reader.switch_tree().unwrap(), entries);
    eprintln!(
        "{} entries, {} plain bytes, {} stored bytes, {elapsed:?} to list",
        entries.len(),
        plain,
        get(72) - start
    );
}

#[test]
fn unsafe_names_drop_only_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        switch_keys: Some(SwitchKeys::parse(switch::KEYS, false).unwrap().into()),
        ..Default::default()
    };
    for name in ["..", "bad/path", "other\\folder", "main"] {
        let program =
            switch::program_nsp(&[("main", b"first"), (name, b"second")], &[("a", b"data")]);
        let mut reader = encode(dir.path(), "unsafe.nsp", &program.img, &options);
        assert!(!reader.has_file_index(), "{name}");
        assert!(reader.switch_tree().is_err());
    }
}

#[test]
fn repeated_nca_names_use_their_partition_only_on_cards() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        switch_keys: Some(SwitchKeys::parse(switch::KEYS, false).unwrap().into()),
        ..Default::default()
    };
    for key_area in [false, true] {
        let card = switch::repeated_nca_xci(key_area);
        let mut reader = encode(dir.path(), "repeated.xci", &card, &options);
        let index = reader.indexed_tree().unwrap().unwrap();
        assert_eq!(reader.switch_tree().unwrap(), index);
        let tree = files(&mut reader);
        assert_eq!(tree.len(), 6);
        assert_eq!(tree["game.nca@1/exefs/main"], b"normal");
        assert_eq!(tree["game.nca@2/exefs/main"], b"secure");
        assert_eq!(tree["other.nca/exefs/main"], b"unique");
    }

    let program = switch::program_nsp(&[("main", b"exe")], &[("sound", b"music")]);
    let strings = u32::from_le_bytes(program.img[8..12].try_into().unwrap()) as usize;
    let nca = &program.img[16 + 24 + strings..];
    let ambiguous = switch::xci(&[("a.nca", nca), ("a.nca", nca)], false);
    let mut reader = encode(dir.path(), "ambiguous.xci", &ambiguous, &options);
    assert!(!reader.has_file_index());
    assert!(reader.switch_tree().is_err());
}

#[test]
fn two_ncas_keep_separate_paths_for_the_same_name() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        switch_keys: Some(SwitchKeys::parse(switch::KEYS, false).unwrap().into()),
        ..Default::default()
    };
    let a = switch::program_nsp(&[("main", b"first")], &[("a", b"data")]);
    let b = switch::program_nsp(&[("main", b"second")], &[("a", b"data")]);
    let nca = |img: &[u8]| {
        let strings = u32::from_le_bytes(img[8..12].try_into().unwrap()) as usize;
        0x10 + 0x18 + strings
    };
    for key_area in [true, false] {
        let card = switch::xci(
            &[
                ("a.nca", &a.img[nca(&a.img)..]),
                ("b.nca", &b.img[nca(&b.img)..]),
            ],
            key_area,
        );
        let mut reader = encode(dir.path(), "merged.xci", &card, &options);
        assert_eq!(
            reader.switch_tree().unwrap(),
            reader.indexed_tree().unwrap().unwrap()
        );
        let tree = files(&mut reader);
        assert_eq!(tree["a.nca/exefs/main"], b"first");
        assert_eq!(tree["b.nca/exefs/main"], b"second");
    }
}
