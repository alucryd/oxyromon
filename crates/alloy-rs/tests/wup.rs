//! Edit the synthetic Wii U disc, and read the result with a decryption and a
//! hash check of the test's own.
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, KeyInit};
use alloy::{Error, Options, Recipe, Sources};
use sha1::{Digest, Sha1};
use test_support::wiiu::{
    COMMON_KEY, DISC_KEY, DISC_KEY_2, SECTOR, TITLE_KEY, game_files, h3, noise, wud_with_free,
};

const KEYS: &[[u8; 16]] = &[COMMON_KEY, DISC_KEY, DISC_KEY_2];

fn build(discs: &[&[u8]], keys: &[[u8; 16]], ops: &str, dir: &Path) -> alloy::Result<Vec<u8>> {
    let inputs = format!("[[inputs]]\nsha1='{}'\n", "0".repeat(40)).repeat(discs.len());
    let recipe = Recipe::parse(
        &format!(
            "version=1\nname='test'\nplatform='wiiu'\nbuilder={{name='wup', version=1}}\n{inputs}{ops}"
        ),
        Some(dir.into()),
    )?;
    let mut sources = Sources {
        inputs: Vec::new(),
        payload: recipe.payload.clone(),
    };
    for disc in discs {
        sources.inputs.push(Box::new(Cursor::new(*disc)));
    }
    let lens: Vec<u64> = discs.iter().map(|disc| disc.len() as u64).collect();
    let options = Options {
        wiiu_keys: keys,
        scratch_dir: Some(dir),
        ..Options::default()
    };
    let layout = alloy::layout_with_options(&recipe, &mut sources, &lens, &mut |_| {}, options)?;
    let mut bytes = vec![];
    sources.stream(&layout.extents, |b| {
        bytes.extend_from_slice(b);
        Ok(())
    })?;
    Ok(bytes)
}

/// The disc with `free` sectors free in its game partition, whose header
/// lists the H3 hash as a real one's does.
fn disc(key: &[u8; 16], free: usize) -> (Vec<u8>, usize) {
    let (mut disc, hashed) = wud_with_free(key, free);
    let at = game_partition(&disc, key);
    disc[at + 0x60..at + 0x74].copy_from_slice(&h3(0x10000));
    (disc, hashed)
}

fn decrypt(key: &[u8; 16], mut iv: [u8; 16], bytes: &[u8]) -> Vec<u8> {
    let cipher = Aes128::new(key.into());
    let mut out = Vec::with_capacity(bytes.len());
    for block in bytes.as_chunks::<16>().0 {
        let mut plain = Array::from(*block);
        cipher.decrypt_block(&mut plain);
        out.extend(plain.iter().zip(iv).map(|(a, b)| a ^ b));
        iv = *block;
    }
    out
}

fn word(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn game_partition(disc: &[u8], key: &[u8; 16]) -> usize {
    let table = decrypt(key, [0; 16], &disc[3 * SECTOR..4 * SECTOR]);
    word(&table, 0x800 + 2 * 0x80 + 0x20) * SECTOR
}

/// Each file by its path, once every hash of its cluster is checked.
fn files(disc: &[u8], key: &[u8; 16], edited: bool) -> BTreeMap<String, Vec<u8>> {
    let start = game_partition(disc, key);
    let part = &disc[start..];
    let fst = decrypt(&TITLE_KEY, [0; 16], &part[SECTOR..2 * SECTOR]);
    let (unit, clusters) = (word(&fst, 4), word(&fst, 8));
    let entry_at = |i: usize| 0x20 + 0x20 * clusters + 0x10 * i;
    let count = word(&fst, entry_at(0) + 8);
    let names = entry_at(count);

    let mut data = vec![Vec::new()];
    for index in 1..clusters {
        let at = 0x20 + 0x20 * index;
        let (offset, sectors) = (word(&fst, at) * SECTOR, word(&fst, at + 4));
        if fst[at + 0x14] != 2 {
            let iv = std::array::from_fn(|i| if i == 1 { index as u8 } else { 0 });
            data.push(decrypt(&TITLE_KEY, iv, &part[offset..][..sectors * SECTOR]));
            continue;
        }
        let blocks = (sectors * SECTOR).div_ceil(0xFC00);
        assert!(blocks <= 16, "one H0 run");
        let mut plain = Vec::new();
        for (i, block) in part[offset..][..blocks * 0x10000]
            .chunks(0x10000)
            .enumerate()
        {
            let area = decrypt(&TITLE_KEY, [0; 16], &block[..0x400]);
            let hash = &area[i * 20..][..20];
            let block = decrypt(&TITLE_KEY, hash[..16].try_into().unwrap(), &block[0x400..]);
            assert_eq!(Sha1::digest(&block)[..], *hash, "H0 of block {i}");
            if edited {
                assert_eq!(Sha1::digest(&area[..0x140])[..], area[0x140..][..20], "H1");
                assert_eq!(
                    Sha1::digest(&area[0x140..0x280])[..],
                    area[0x280..][..20],
                    "H2"
                );
                assert_eq!(
                    Sha1::digest(&area[0x280..0x3C0])[..],
                    part[0x60..0x74],
                    "H3"
                );
            }
            plain.extend(block);
        }
        data.push(plain);
    }

    let mut files = BTreeMap::new();
    let mut dirs: Vec<(String, usize)> = vec![];
    for i in 1..count {
        let entry = &fst[entry_at(i)..][..16];
        while dirs.last().is_some_and(|dir| dir.1 <= i) {
            dirs.pop();
        }
        let name = &fst[names + (word(entry, 0) & 0xFF_FFFF)..];
        let name = &name[..name.iter().position(|&b| b == 0).unwrap()];
        let parent = dirs.last().map_or("", |dir| &dir.0);
        let path = format!("{parent}{}", std::str::from_utf8(name).unwrap());
        if entry[0] & 1 == 1 {
            dirs.push((format!("{path}/"), word(entry, 8)));
        } else {
            let cluster = &data[entry[15] as usize];
            let offset = word(entry, 4) * unit;
            files.insert(path, cluster[offset..offset + word(entry, 8)].to_vec());
        }
    }
    files
}

/// `ops` on `disc`: the files are those `edits` leave, and nothing outside
/// the game partition's changes.
fn check(disc: &[u8], ops: &str, edits: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let tmp = tempfile::tempdir().unwrap();
    for (i, (_, data)) in edits.iter().enumerate() {
        std::fs::write(tmp.path().join(i.to_string()), data).unwrap();
    }
    let bytes = build(&[disc], KEYS, ops, tmp.path()).unwrap();
    assert_eq!(bytes.len(), disc.len());
    let mut wanted = files(disc, &DISC_KEY, false);
    assert_eq!(wanted.len(), 8, "with the two hidden ones");
    for (path, data) in edits {
        assert!(wanted.insert((*path).into(), data.clone()).is_some());
    }
    let hashed = edits.iter().any(|(path, _)| path.starts_with("content/"));
    assert!(files(&bytes, &DISC_KEY, hashed) == wanted);
    let start = game_partition(disc, &DISC_KEY);
    assert!(bytes[..start] == disc[..start]);
    assert!(build(&[&bytes], KEYS, "", tmp.path()).unwrap() == bytes);
    // It converts as any disc does.
    let (iso, ore) = (tmp.path().join("out.iso"), tmp.path().join("out.ore"));
    std::fs::write(&iso, &bytes).unwrap();
    ore_rs::compress(&iso, &ore, &Default::default(), KEYS, &mut |_| {}).unwrap();
    ore_rs::decompress(&ore, &iso, &mut |_| {}).unwrap();
    assert!(std::fs::read(&iso).unwrap() == bytes);
    bytes
}

fn replace(edits: &[(&str, Vec<u8>)]) -> String {
    (edits.iter().enumerate())
        .map(|(i, (path, _))| format!("[[ops]]\nreplace='{path}'\nfile='{i}'\n"))
        .collect()
}

#[test]
fn unchanged_discs_come_back_byte_for_byte() {
    let (disc, _) = disc(&DISC_KEY, 6);
    let tmp = tempfile::tempdir().unwrap();
    assert!(build(&[&disc], KEYS, "", tmp.path()).unwrap() == disc);
    // The test reads what the fixture wrote.
    let read = files(&disc, &DISC_KEY, false);
    for (path, data) in game_files().1 {
        assert!(read[path.split_once('/').unwrap().1] == data, "{path}");
    }
}

#[test]
fn smaller_files_keep_their_places() {
    let (disc, hashed) = disc(&DISC_KEY, 6);
    let edits = [
        ("content/data.bin", noise(5000, 9)),
        ("meta/meta.xml", b"<menu/>".to_vec()),
        ("content/sub/small.txt", Vec::new()),
    ];
    let bytes = check(&disc, &replace(&edits), &edits);
    // Only the hashes of the blocks that kept their data change.
    let second = hashed + 0x10000;
    assert!(bytes[second..second + 0x400] != disc[second..second + 0x400]);
    assert!(bytes[second + 0x400..second + 0x10000] == disc[second + 0x400..second + 0x10000]);
}

#[test]
fn a_file_that_grows_takes_a_gap_or_the_end_of_its_cluster() {
    let (disc, _) = disc(&DISC_KEY, 6);
    // Shrinking data.bin does not leave a gap for the other in one build's
    // first pass, but does by the time files move.
    let edits = [
        ("content/data.bin", noise(100, 9)),
        ("content/sub/small.txt", noise(0x10000, 10)),
        ("content/empty.bin", noise(3, 11)),
    ];
    check(&disc, &replace(&edits), &edits);
    // Two more blocks, in the free sectors after the last cluster.
    let edits = [("content/data.bin", noise(0xFC00 * 2, 9))];
    check(&disc, &replace(&edits), &edits);
    let edits = [("content/sub/small.txt", noise(0xFC00 * 2, 9))];
    check(&disc, &replace(&edits), &edits);
}

#[test]
fn a_cluster_hemmed_in_moves_whole() {
    // The raw cluster is followed by the hashed one.
    let (disc, _) = disc(&DISC_KEY, 20);
    let edits = [("code/game.rpx", noise(200_000, 9))];
    let bytes = check(&disc, &replace(&edits), &edits);
    let start = game_partition(&disc, &DISC_KEY);
    // Where it was stays as it was.
    let old = start + 2 * SECTOR..start + 3 * SECTOR;
    assert!(bytes[old.clone()] == disc[old]);

    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("0"), noise(SECTOR * 30, 9)).unwrap();
    let ops = replace(&edits);
    assert!(matches!(
        build(&[&disc], KEYS, &ops, tmp.path()),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn files_are_taken_from_another_disc() {
    let (base, _) = disc(&DISC_KEY, 6);
    let (other, _) = disc(&DISC_KEY_2, 6);
    let tmp = tempfile::tempdir().unwrap();
    let ops = "[[ops]]\ntake='code/app.xml'\nfrom=1\nto='content/data.bin'\n";
    let bytes = build(&[&base, &other], KEYS, ops, tmp.path()).unwrap();
    let mut wanted = files(&base, &DISC_KEY, false);
    wanted.insert("content/data.bin".into(), wanted["code/app.xml"].clone());
    assert!(files(&bytes, &DISC_KEY, true) == wanted);
}

#[test]
fn new_paths_wrong_keys_and_damage_are_refused() {
    let (mut disc, hashed) = disc(&DISC_KEY, 6);
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("0"), b"0").unwrap();
    for op in [
        "add='content/new.bin'\nfile='0'",
        "delete='content/data.bin'",
        "take='content/data.bin'\nfrom=0\nto='content/new.bin'",
    ] {
        let result = build(&[&disc], KEYS, &format!("[[ops]]\n{op}"), tmp.path());
        assert!(matches!(result, Err(Error::Unsupported(_))), "{op}");
    }
    for keys in [&[][..], &[COMMON_KEY], &[DISC_KEY]] {
        assert!(matches!(
            build(&[&disc], keys, "", tmp.path()),
            Err(Error::WrongSource(_))
        ));
    }
    // A block that fails its hash is not taken for the file it held.
    disc[hashed + 0x500] ^= 1;
    let ops = "[[ops]]\ntake='content/data.bin'\nfrom=0\nto='code/app.xml'";
    assert!(build(&[&disc], KEYS, ops, tmp.path()).is_err());
    // Corrupt tables are errors, never panics.
    let start = game_partition(&disc, &DISC_KEY);
    for at in (start..start + 0x30).chain(3 * SECTOR..3 * SECTOR + 0x40) {
        let mut disc = disc.clone();
        disc[at] ^= 0xFF;
        let _ = build(&[&disc], KEYS, "", tmp.path());
    }
}

#[test]
fn a_diff_builds_the_mod_again() {
    let (disc, _) = disc(&DISC_KEY, 6);
    let tmp = tempfile::tempdir().unwrap();
    let edits = [
        ("content/data.bin", noise(5000, 9)),
        ("meta/meta.xml", b"<menu/>".to_vec()),
    ];
    for (i, (_, data)) in edits.iter().enumerate() {
        std::fs::write(tmp.path().join(i.to_string()), data).unwrap();
    }
    let image = build(&[&disc], KEYS, &replace(&edits), tmp.path()).unwrap();
    let (base, modded) = (tmp.path().join("base"), tmp.path().join("modded"));
    std::fs::write(&base, &disc).unwrap();
    std::fs::write(&modded, &image).unwrap();
    let output = tmp.path().join("recipe.toml");
    let options = Options {
        wiiu_keys: KEYS,
        ..Options::default()
    };
    let recipe = alloy::diff("wiiu", &[&base], &modded, &output, options, &mut |_| {}).unwrap();
    assert_eq!(recipe.ops.len(), 2);
    let mut sources = Sources {
        inputs: vec![Box::new(Cursor::new(&disc))],
        payload: recipe.payload.clone(),
    };
    let lens = [disc.len() as u64];
    let layout =
        alloy::layout_with_options(&recipe, &mut sources, &lens, &mut |_| {}, options).unwrap();
    let mut out = Vec::new();
    (sources.stream(&layout.extents, |bytes| {
        out.extend_from_slice(bytes);
        Ok(())
    }))
    .unwrap();
    assert!(out == image);
}
