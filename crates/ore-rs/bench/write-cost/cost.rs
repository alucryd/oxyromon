// SPDX-License-Identifier: GPL-3.0-or-later
// Built only in measure.py's disposable checkout.
use ore_rs::{Codec, Options, Profile, Reader, StoreBatch, costs};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{Duration, Instant};

const STORE: &str = ".ore-store";

fn io() -> [u64; 3] {
    let report = fs::read_to_string("/proc/self/io").unwrap();
    ["wchar: ", "write_bytes: ", "cancelled_write_bytes: "].map(|key| {
        report
            .lines()
            .find_map(|s| s.strip_prefix(key))
            .unwrap()
            .parse()
            .unwrap()
    })
}

fn direct(
    batch: &mut StoreBatch,
    recipe: &alloy::Recipe,
    paths: &[&Path],
    name: &str,
    output: &Path,
    options: &Options,
) {
    let mut sources = alloy::Sources {
        inputs: vec![],
        payload: recipe.payload.clone(),
    };
    let mut lens = vec![];
    for path in paths {
        let file = File::open(path).unwrap();
        lens.push(file.metadata().unwrap().len());
        sources.inputs.push(Box::new(BufReader::new(file)));
    }
    let layout = alloy::layout(recipe, &mut sources, &lens, &mut |_| {}).unwrap();
    batch
        .compress_source(
            &mut alloy::Image::new(&layout, sources),
            name,
            output,
            options,
            &|size, crc32, sha1| {
                let hashes = alloy::Hashes {
                    size,
                    crc32: format!("{crc32:08x}"),
                    sha1: sha1.iter().map(|b| format!("{b:02x}")).collect(),
                };
                alloy::check_output(recipe, &hashes)
                    .map_err(|e| ore_rs::Error::Corrupt(e.to_string()))
            },
            &mut |_| {},
        )
        .unwrap();
}

fn verify(expected: &[String]) {
    let store = Path::new(STORE);
    assert_eq!(
        fs::read(store.join("store.index")).unwrap(),
        fs::read(store.join("store.index.copy")).unwrap()
    );
    let mut buf = vec![0; 1 << 20];
    let mut want = buf.clone();
    for (i, path) in expected.iter().enumerate() {
        let mut reader = Reader::open(Path::new(&format!("out{i}.ore"))).unwrap();
        let mut file = File::open(path).unwrap();
        assert_eq!(reader.size(), file.metadata().unwrap().len());
        for pos in (0..reader.size()).step_by(buf.len()) {
            let n = buf.len().min((reader.size() - pos) as usize);
            reader.read_at(pos, &mut buf[..n]).unwrap();
            file.read_exact(&mut want[..n]).unwrap();
            assert!(buf[..n] == want[..n], "output {i} near {pos}");
        }
    }
    let checked = ore_rs::check_store(store, false, &mut |_| {}).unwrap();
    assert_eq!(
        (checked.damaged, checked.repaired, checked.lost_groups),
        (0, 0, 0)
    );
    assert!(checked.lost_games.is_empty());
    let count = fs::read_dir(".")
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "ore")
        })
        .count();
    let refs = ore_rs::recount(store, &mut |_| {}).unwrap();
    assert_eq!((refs.games, refs.unreadable), (count as u64, 0));
    // recount saves the index iff any chunk's reference count changed.
    assert_eq!(costs::index.load(std::sync::atomic::Ordering::Relaxed), 0);
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args[0] == "verify" {
        return verify(&args[1..]);
    }
    let rebuild = args[0] == "rebuild";
    let options = Options {
        profile: Profile::Stream,
        codec: Codec::Zstd,
        platform: Some(if args[2] == "nds" { "nds" } else { "3ds" }),
        ..Default::default()
    };
    // Each job is a recipe path followed by its input paths in recipe order.
    let mut jobs = &args[3..];
    let mut batch = None;
    let mut commits = Duration::ZERO;
    let mut temp = 0;
    let mut outputs = 0;
    let before = io();
    let start = Instant::now();
    while !jobs.is_empty() {
        let recipe = alloy::Recipe::open(Path::new(&jobs[0])).unwrap();
        let (inputs, rest) = jobs[1..].split_at(recipe.inputs.len());
        jobs = rest;
        let paths: Vec<_> = inputs.iter().map(Path::new).collect();
        let name = format!("out{outputs}.{}", args[2]);
        let output = format!("out{outputs}.ore");
        let writer =
            batch.get_or_insert_with(|| StoreBatch::open(Path::new(STORE), &options).unwrap());
        if rebuild {
            temp += alloy::compile(&recipe, &paths, Path::new(&name), &mut |_| {})
                .unwrap()
                .size;
            writer
                .compress(
                    Path::new(&name),
                    Path::new(&output),
                    &options,
                    &[],
                    &mut |_| {},
                )
                .unwrap();
        } else {
            direct(writer, &recipe, &paths, &name, Path::new(&output), &options);
        }
        outputs += 1;
        if args[1] == "each" || jobs.is_empty() {
            let t = Instant::now();
            batch.take().unwrap().commit(&mut |_| {}).unwrap();
            commits += t.elapsed();
        }
    }
    let us = start.elapsed().as_micros();
    let after = io();
    let thin: u64 = (0..outputs)
        .map(|i| fs::metadata(format!("out{i}.ore")).unwrap().len())
        .sum();
    // Thin header placeholder, then final header in place. alloy::compile syncs each image once.
    let thin_writes = thin + 192 * outputs;
    let syncs =
        costs::syncs.load(std::sync::atomic::Ordering::Relaxed) + if rebuild { outputs } else { 0 };
    print!(
        "{us} {} {syncs} {temp} {thin} {thin_writes}",
        commits.as_micros()
    );
    costs::report();
    for (a, b) in after.into_iter().zip(before) {
        print!(" {}", a - b);
    }
    println!();
}
