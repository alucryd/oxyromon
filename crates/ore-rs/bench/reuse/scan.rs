// SPDX-License-Identifier: GPL-3.0-or-later
//! Time sequential tree reads on the large fixture with default read-ahead.
use ore_rs::Reader;
use std::path::Path;
use std::time::Instant;

fn main() {
    let mut reader = Reader::open(Path::new("game.ore")).unwrap();
    let files: Vec<_> = reader
        .tree()
        .unwrap()
        .into_iter()
        .filter(|e| !e.dir)
        .collect();
    assert_eq!(files.len(), 65536);
    let mut buf = [0; 23];
    let start = Instant::now();
    for file in &files {
        reader.read_tree(file, 0, &mut buf).unwrap();
    }
    println!(
        "{} us, {} group decodes",
        start.elapsed().as_micros(),
        reader.group_decodes()
    );
}
