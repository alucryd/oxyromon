// SPDX-License-Identifier: GPL-3.0-or-later
use alloy::tree::Data;
use ore_rs::Reader;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;
use test_support::{ctr, nds, switch, vita};

type Files = BTreeMap<String, (u64, u64)>;

fn payloads(case: &str, variant: &str) -> Vec<(String, Vec<u8>)> {
    let count = match case {
        "large" => 65536,
        "vita" => 48,
        _ => 1024,
    };
    let mut files: Vec<_> = (0..count)
        .map(|i: u32| {
            let len = match case {
                "large" => 23,
                "vita" => 16385 + i as usize * 29,
                _ if i == 0 => 7,
                _ if i == 1 => 512 * 1024 + 3,
                _ => 256 + i as usize % 511,
            };
            let mut data = vec![0; len];
            blake3::Hasher::new()
                .update(&i.to_le_bytes())
                .finalize_xof()
                .fill(&mut data);
            (format!("f{i:05}"), data)
        })
        .collect();
    if variant == "move" {
        files.reverse();
        // NitroFS's fixture assigns physical positions by name.
        if case == "nds" {
            for (i, (path, _)) in files.iter_mut().enumerate() {
                *path = format!("f{i:05}");
            }
        }
    } else if variant == "fragment" {
        // Odd stride permutes all 1,024 entries, separating neighbours.
        assert_eq!(files.len(), 1024);
        files.sort_by_key(|(name, _)| (name[1..].parse::<usize>().unwrap() * 513) % 1024);
    } else if variant == "edit" {
        let data = &mut files[1].1;
        let at = data.len() / 2 + 1;
        data[at] ^= 1;
    }
    files
}

fn fixture(case: &str, variant: &str) -> (Vec<u8>, Files, Vec<u8>) {
    let files = payloads(case, variant);
    let slices: Vec<_> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let mut ranges = Files::new();
    let mut plain = Vec::new();
    let img = match case {
        "nds" => nds::card(0, &slices, 255, false),
        "vita" => {
            let card = vita::game_card(&files);
            // Root directory followed by one cluster per file.
            let mut at = card.img.len() - 4096 - files.len() * 32768;
            for (name, data) in files {
                assert!(card.img[at..].starts_with(&data));
                ranges.insert(name, (at as u64, data.len() as u64));
                at += 32768;
            }
            card.img
        }
        "switch" => {
            let program = switch::hashed_program_nsp(&slices, &[]);
            plain.resize(program.img.len(), 0);
            for ((name, data), (at, len)) in files.into_iter().zip(program.files) {
                plain[at..at + len].copy_from_slice(&data);
                ranges.insert(
                    format!("00112233445566778899aabbccddeeff.nca/exefs/{name}"),
                    (at as u64, len as u64),
                );
            }
            program.img
        }
        "3ds" | "large" => {
            let owned: Vec<_> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
            ctr::card(&[], &owned).img
        }
        _ => unreachable!(),
    };
    (img, ranges, plain)
}

fn reference(path: &Path) -> Files {
    let file = File::open(path).unwrap();
    let len = file.metadata().unwrap().len();
    let mut sources = alloy::Sources {
        inputs: vec![Box::new(file)],
        payload: None,
    };
    let tree = if path.extension().unwrap() == "nds" {
        alloy::nds::read_card(&mut sources, 0, len).unwrap().tree
    } else {
        alloy::ctr::read_card(&mut sources, 0, len).unwrap().tree
    };
    tree.files
        .into_iter()
        .map(|(name, data)| {
            let Data::Input { offset, len, .. } = data else {
                panic!()
            };
            (name, (offset, len))
        })
        .collect()
}

// Produce a private list of reference spans and hashes, including files
// the older writer couldn't list. These lists never enter the results.
fn manifest(path: &Path, mut ranges: Files, plain: Vec<u8>) {
    let mut image = File::open(path).unwrap();
    if ranges.is_empty() {
        ranges = reference(path);
    }
    let mut lines = String::new();
    for (name, (offset, len)) in ranges {
        assert!(!name.contains(['\n', '\t', '\r']));
        let mut hash = blake3::Hasher::new();
        if plain.is_empty() {
            image.seek(SeekFrom::Start(offset)).unwrap();
            assert_eq!(
                std::io::copy(&mut (&mut image).take(len), &mut hash).unwrap(),
                len
            );
        } else {
            hash.update(&plain[offset as usize..(offset + len) as usize]);
        }
        lines.push_str(&format!("{offset}\t{len}\t{}\t{name}\n", hash.finalize()));
    }
    fs::write(path.with_extension("files"), lines).unwrap();
}

fn inspect(ore: &Path, path: &Path, seeds: &[String]) {
    let start = Instant::now();
    let mut reader = Reader::open(ore).unwrap();
    let open = start.elapsed().as_micros();
    let start = Instant::now();
    let mut files = reader.tree().unwrap();
    let list = start.elapsed().as_micros();
    files.retain(|f| !f.dir);
    let mut cold = 0;
    let mut warm = 0;
    let mut buf = vec![0; 1 << 20];
    if !files.is_empty() {
        for i in 0..32_u64 {
            let mut fresh = Reader::open(ore).unwrap();
            let seed = i.wrapping_mul(0x9e3779b97f4a7c15);
            let f = &files[(seed >> 16) as usize % files.len()];
            let n = f.size.min(4096);
            let at = seed % (f.size - n + 1);
            for total in [&mut cold, &mut warm] {
                let start = Instant::now();
                fresh.read_tree(f, at, &mut buf[..n as usize]).unwrap();
                *total += start.elapsed().as_nanos();
            }
        }
    }
    let mut image = File::open(path).unwrap();
    let size = image.metadata().unwrap().len();
    assert_eq!(size, reader.size());
    let mut expected = buf.clone();
    let mut decoder = Reader::open(ore).unwrap();
    let mut decode = std::time::Duration::ZERO;
    for offset in (0..size).step_by(buf.len()) {
        let len = (size - offset).min(buf.len() as u64) as usize;
        let start = Instant::now();
        decoder.read_at(offset, &mut buf[..len]).unwrap();
        decode += start.elapsed();
        image.read_exact(&mut expected[..len]).unwrap();
        assert!(buf[..len] == expected[..len]);
    }
    drop(decoder);
    let (areas, records, meta, index) = reader.bench_counts();
    let mut ids = HashSet::new();
    let mut hashes = HashSet::new();
    for seed in seeds {
        let base = Reader::open(Path::new(seed)).unwrap();
        assert_eq!(base.store_uuid(), reader.store_uuid());
        ids.extend(base.bench_records().into_iter().map(|(_, _, id)| id));
        let manifest = fs::read_to_string(Path::new(seed).with_extension("files")).unwrap();
        hashes.extend(
            manifest
                .lines()
                .map(|s| s.split('\t').nth(2).unwrap().to_string()),
        );
    }
    let spans = reader.bench_records();
    let manifest = fs::read_to_string(path.with_extension("files")).unwrap();
    let mut entries = BTreeMap::new();
    for file in &files {
        assert!(entries.insert(file.path.as_str(), file).is_none());
    }
    if reader.has_file_index() || !files.is_empty() {
        assert_eq!(entries.len(), manifest.lines().count());
    }
    // Verification visits every tiny file in order. Keep speculative reads
    // out of that pass. Timed reads above use the default reader.
    let mut reader = Reader::open_ahead(ore, 0, ore_rs::READ_AHEAD_OFF).unwrap();
    let (mut kept, mut eligible, mut shared, mut unchanged) = (0, 0, 0, 0);
    for line in manifest.lines() {
        let mut fields = line.split('\t');
        let offset: u64 = fields.next().unwrap().parse().unwrap();
        let len: u64 = fields.next().unwrap().parse().unwrap();
        let hash = fields.next().unwrap();
        let name = fields.next().unwrap();
        if !entries.is_empty() {
            let file = entries[name];
            assert_eq!(file.size, len);
            let mut actual = blake3::Hasher::new();
            for at in (0..len).step_by(buf.len()) {
                let n = (len - at).min(buf.len() as u64) as usize;
                reader.read_tree(file, at, &mut buf[..n]).unwrap();
                actual.update(&buf[..n]);
            }
            assert_eq!(actual.finalize().to_string(), hash);
        }
        if hashes.contains(hash) && len > 0 {
            unchanged += len;
            let first = spans.partition_point(|&(_, end, _)| end <= offset);
            for &(start, end, id) in &spans[first..] {
                if start >= offset + len {
                    break;
                }
                if ids.contains(&id) {
                    shared += end.min(offset + len) - start.max(offset);
                }
                if start >= offset && end <= offset + len {
                    eligible += 1;
                    kept += usize::from(ids.contains(&id));
                }
            }
        }
    }
    let (runs, longest, saved, pages) = reader.bench_runs();
    println!(
        "{areas} {records} {meta} {index} {} {open} {list} {} {} {} {kept} {eligible} {shared} {unchanged} {runs} {longest} {saved} {pages}",
        files.len(),
        cold / 32,
        warm / 32,
        decode.as_micros()
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let path = Path::new(&args[2]);
    match args[1].as_str() {
        "fixture" => {
            let (img, ranges, plain) = fixture(&args[3], &args[4]);
            fs::write(path, img).unwrap();
            manifest(path, ranges, plain);
        }
        "manifest" => manifest(path, Files::new(), vec![]),
        _ => inspect(Path::new(&args[1]), path, &args[3..]),
    }
}
