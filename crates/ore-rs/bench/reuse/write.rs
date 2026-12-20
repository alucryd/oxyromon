// SPDX-License-Identifier: GPL-3.0-or-later
use ore_rs::{Codec, Options, Profile, SwitchKeys};
use std::path::Path;
use std::time::Instant;

include!("stream.inc");

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = Path::new(&args[1]);
    let output = Path::new(&args[2]);
    let store = Path::new(".ore-store");
    let ext = input.extension().unwrap().to_str().unwrap();
    let options = Options {
        profile: Profile::Stream,
        codec: Codec::Zstd,
        platform: match ext {
            "nds" => Some("nds"),
            "3ds" => Some("3ds"),
            _ => None,
        },
        switch_keys: (ext == "nsp").then(|| {
            SwitchKeys::parse(test_support::switch::KEYS, false)
                .unwrap()
                .into()
        }),
        ..Default::default()
    };
    let start = Instant::now();
    if args[3] == "standalone" {
        ore_rs::compress(input, output, &options, &[], &mut |_| {}).unwrap();
    } else {
        if !store.exists() {
            ore_rs::create_store(store, &Default::default()).unwrap();
        }
        if !alloy(&args, &options) {
            ore_rs::compress_to_store(input, output, store, &options, &[], &mut |_| {}).unwrap();
        }
    }
    report(start);
}

fn report(start: Instant) {
    let us = start.elapsed().as_micros();
    let io = std::fs::read_to_string("/proc/self/io").unwrap();
    let count = |key| io.lines().find_map(|s| s.strip_prefix(key)).unwrap();
    println!("{us} {} {}", count("rchar: "), count("wchar: "));
}
