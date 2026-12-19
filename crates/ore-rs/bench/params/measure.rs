// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::vita_pfs;
use std::io::Read;
use std::time::Instant;

fn collect(dir: &Path, files: &mut Vec<(u64, Option<PathBuf>)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() && entry.file_name() != "sce_pfs" {
            collect(&entry.path(), files);
        } else if kind.is_file()
            && entry.file_name() != "param.sfo"
            && entry.file_name() != "clearsign"
        {
            let size = entry.metadata().unwrap().len();
            if size > 0 {
                files.push((size, Some(entry.path())));
            }
        }
    }
}

// Model one contiguous PFS extent per payload with raw cluster slack.
// This exercises the real segmenter, packer and reader, without inventing
// a license, file system or PFS database.
fn model(input: &Path, output: &Path) {
    let mut files = vec![];
    if let Ok(n) = input.to_str().unwrap().parse::<usize>() {
        files.extend((0..n).map(|i| (4097 + (i * 31 % 4096) as u64, None)));
    } else {
        collect(input, &mut files);
        files.sort();
    }
    assert!(!files.is_empty());
    let mut size = 0u64;
    let mut ranges = vec![];
    for (i, (len, path)) in files.into_iter().enumerate() {
        ranges.push((size, len, (i, path)));
        size += len.next_multiple_of(32768);
    }
    let options = Options::default();
    let mut encoder = Encoder::new(output, &options, None).unwrap();
    let cuts = file_cuts::FileCuts::default();
    let mut areas = vec![];
    let mut buf = vec![0; 1 << 20];
    let mut hash = blake3::Hasher::new();
    let key = [42; 16];
    for (start, len, extent) in file_cuts::tile(size, ranges) {
        let records = encoder.records;
        let mut file = extent
            .as_ref()
            .and_then(|(_, p)| p.as_ref())
            .map(|p| File::open(p).unwrap());
        let mask = extent.map(|(i, _)| (i as u128 + 1).to_le_bytes());
        cuts.write(
            start,
            len,
            &mut encoder,
            &mut buf,
            |at, bytes| {
                if let Some(file) = &mut file {
                    file.read_exact(bytes)?;
                } else if let Some(mask) = mask {
                    blake3::Hasher::new()
                        .update(&mask)
                        .finalize_xof()
                        .fill(bytes);
                } else {
                    bytes.fill(0);
                }
                if let Some(mask) = &mask {
                    let mut logical = bytes.to_vec();
                    vita_pfs::encrypt(&key, mask, (at - start) / vita_pfs::SECTOR, &mut logical);
                    hash.update(&logical);
                } else {
                    hash.update(bytes);
                }
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
        areas.push(Area {
            hash: None,
            iv: mask.map(|m| m.to_vec()),
            len,
            file: Some("Synthetic Vita Title (World).vci".into()),
            kind: if mask.is_some() {
                AreaKind::VitaPfs
            } else {
                AreaKind::Raw
            },
            wiiu: None,
            codec: None,
            frame: None,
            start,
            keyreq: None,
            period: None,
            records: encoder.records - records,
            sectors: None,
            title_key: mask.map(|_| key.to_vec()),
            exceptions: vec![],
        });
    }
    let logical = *hash.finalize().as_bytes();
    let mut provenance = placeholder_provenance(options.codec);
    provenance.decrypt_policy = Some(DecryptPolicy::StoredDecrypted);
    let meta = Meta {
        media: Media {
            cue: None,
            sbi: None,
            size,
            areas,
            class: MEDIA_GAMECARD,
            ticket: None,
            platform: "vita".into(),
        },
        store: None,
        ledger: vec![],
        identity: vec![Identity {
            algo: "blake3-256".into(),
            view: "logical".into(),
            value: logical.to_vec(),
        }],
        provenance,
    };
    encoder.finish(meta, &options, logical).unwrap();
}

fn median(mut values: Vec<u128>) -> u128 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn measure(path: &Path) {
    let open = || Reader::open_ahead(path, 8 << 20, crate::reader::READ_AHEAD_OFF).unwrap();
    drop(open());
    let mut opens = vec![];
    for _ in 0..15 {
        let start = Instant::now();
        let reader = open();
        opens.push(start.elapsed().as_nanos());
        drop(reader);
    }
    let mut hashes = vec![];
    let mut reads = [vec![], vec![]];
    let mut buf = [0; 4096];
    for (i, times) in reads.iter_mut().enumerate() {
        let mut reader = open();
        let mut hash = blake3::Hasher::new();
        // Sample encrypted bytes uniformly. Otherwise most synthetic reads
        // land entirely in the generated cluster padding.
        let mut total = 0;
        let mut spans = Vec::new();
        for area in &reader.meta.media.areas {
            if matches!(area.kind, AreaKind::Ctr | AreaKind::VitaPfs) {
                let len = area
                    .len
                    .min((reader.size() - 4095).saturating_sub(area.start));
                spans.push((total, area.start));
                total += len;
            }
        }
        assert!(total > 0);
        let mut state = 123456789u64;
        for _ in 0..511 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let offset = state % total;
            let (base, start) = spans[spans.partition_point(|&(base, _)| base <= offset) - 1];
            let at = start + (offset - base);
            let start = Instant::now();
            if i == 0 {
                reader.read_at(at, &mut buf).unwrap();
            } else {
                reader.read_tree_range(at, &mut buf).unwrap();
            }
            times.push(start.elapsed().as_nanos());
            hash.update(&buf);
        }
        hashes.push(hash.finalize());
    }
    assert!(hashes[0] != hashes[1]);
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let rss = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    let [logical, plain] = reads;
    println!(
        "{} {} {} {} {}",
        median(opens),
        rss,
        median(logical),
        median(plain),
        blake3::hash(&[hashes[0].as_bytes().as_slice(), hashes[1].as_bytes()].concat())
    );
}

pub fn run() {
    let args: Vec<_> = std::env::args_os().collect();
    let path = Path::new(&args[2]);
    match args[1].to_str().unwrap() {
        "model" => model(path, Path::new(&args[3])),
        "switch" => {
            use test_support::switch::{KEYS, program_nsp};
            let output = Path::new(&args[3]);
            let input = output.with_extension("nsp");
            let card = program_nsp(&[("main", &[1; 32768])], &[("data", &[2; 65536])]);
            std::fs::write(&input, card.img).unwrap();
            let opts = Options {
                switch_keys: Some(SwitchKeys::parse(KEYS, false).unwrap().into()),
                ..Default::default()
            };
            compress(&input, output, &opts, &[], &mut |_| {}).unwrap();
        }
        #[cfg(feature = "table")]
        "prepare" => crate::table::prepare(path, Path::new(&args[3])),
        "read" => measure(path),
        _ => unreachable!(),
    }
}
