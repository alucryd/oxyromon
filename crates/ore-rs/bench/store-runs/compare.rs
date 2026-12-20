// SPDX-License-Identifier: GPL-3.0-or-later
use ore_rs::Reader;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

fn pack(image: &Path) {
    let mut ids = HashSet::new();
    let reader = Reader::open(Path::new("game.ore")).unwrap();
    let uuid = reader.store_uuid();
    for i in 0.. {
        let path = format!("{i}.ore");
        if !Path::new(&path).exists() {
            break;
        }
        let seed = Reader::open(Path::new(&path)).unwrap();
        assert_eq!(seed.store_uuid(), uuid);
        ids.extend(seed.bench_records().into_iter().map(|(_, _, id)| id));
    }
    let mut boundaries = HashSet::new();
    for line in fs::read_to_string(image.with_extension("files"))
        .unwrap()
        .lines()
    {
        let mut fields = line.split('\t');
        let offset: u64 = fields.next().unwrap().parse().unwrap();
        let size: u64 = fields.next().unwrap().parse().unwrap();
        if size != 0 {
            boundaries.extend([offset, offset + size]);
        }
    }
    let output = Path::new("game.runs");
    reader.pack_runs(output, &boundaries, ids).unwrap();
    let mut runs = Reader::open_runs(output).unwrap();
    let mut file = File::open(image).unwrap();
    assert_eq!(file.metadata().unwrap().len(), runs.size());
    let mut expected = vec![0; 1 << 20];
    let mut actual = expected.clone();
    for offset in (0..runs.size()).step_by(expected.len()) {
        let n = (runs.size() - offset).min(expected.len() as u64) as usize;
        file.read_exact(&mut expected[..n]).unwrap();
        runs.read_at(offset, &mut actual[..n]).unwrap();
        assert!(actual[..n] == expected[..n]);
    }
}

fn measure(path: &Path) {
    let open = || {
        if path.extension().unwrap() == "ore" {
            Reader::open(path).unwrap()
        } else {
            Reader::open_runs(path).unwrap()
        }
    };
    let mut times = Vec::new();
    let mut cold = Duration::ZERO;
    let mut warm = Duration::ZERO;
    let mut hash = blake3::Hasher::new();
    let mut buf = [0; 4096];
    for i in 0..32_u64 {
        let start = Instant::now();
        let mut reader = open();
        times.push(start.elapsed());
        let seed = i.wrapping_mul(0x9e3779b97f4a7c15);
        let at = seed % (reader.size() - buf.len() as u64 + 1);
        for total in [&mut cold, &mut warm] {
            let start = Instant::now();
            reader.read_at(at, &mut buf).unwrap();
            *total += start.elapsed();
            hash.update(&buf);
        }
    }
    times.sort();
    println!(
        "{} {} {} {}",
        times[16].as_nanos(),
        cold.as_nanos() / 32,
        warm.as_nanos() / 32,
        hash.finalize()
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    match args[1].as_str() {
        "pack" => pack(Path::new(&args[2])),
        "check" => Reader::check_runs(),
        path => measure(Path::new(path)),
    }
}
