//! Known offsets and contents from test-support's independent disc writer.
use std::io::Cursor;
use std::path::Path;

use alloy::{Error, Recipe, Sources};
use test_support::gcwii::gamecube_disc;

const SIZE: usize = 0x180000;
const FST: usize = 0x20000;

fn plan<'a>(
    inputs: &[&'a [u8]],
    ops: &str,
    payload: &Path,
) -> alloy::Result<(alloy::Layout, Sources<'a>)> {
    let recipe = Recipe::parse(
        &format!(
            "version = 1\nname = 'Game'\nplatform = 'gamecube'\n{}{}",
            format!("[[inputs]]\nsha1 = '{}'\n", "0".repeat(40)).repeat(inputs.len()),
            ops
        ),
        Some(payload.into()),
    )?;
    let builder = alloy::builder(&recipe)?;
    assert_eq!((builder.name.as_str(), builder.version), ("gcm", 1));
    let mut sources = Sources {
        inputs: vec![],
        payload: recipe.payload.clone(),
    };
    let mut lens = vec![];
    for input in inputs {
        sources.inputs.push(Box::new(Cursor::new(*input)));
        lens.push(input.len() as u64);
    }
    let layout = alloy::layout(&recipe, &mut sources, &lens, &mut |_| {})?;
    Ok((layout, sources))
}

fn build(inputs: &[&[u8]], ops: &str, payload: &Path) -> alloy::Result<Vec<u8>> {
    let (layout, mut sources) = plan(inputs, ops, payload)?;
    let mut out = vec![];
    sources.stream(&layout.extents, |bytes| {
        out.extend_from_slice(bytes);
        Ok(())
    })?;
    Ok(out)
}

fn word(image: &[u8], at: usize) -> usize {
    u32::from_be_bytes(image[at..at + 4].try_into().unwrap()) as usize
}

#[test]
fn round_trip_keeps_junk_name_padding_and_reserved_space() {
    let dir = tempfile::tempdir().unwrap();
    let mut disc = gamecube_disc(SIZE);
    disc[0x42c..0x430].copy_from_slice(&0x100u32.to_be_bytes());
    disc[FST + 80] = 0xa5;
    let out = build(&[&disc], "", dir.path()).unwrap();
    assert_eq!(out.len(), disc.len());
    assert!(out == disc);
}

#[test]
fn edits_write_directory_boundaries_and_shift_jis_names() {
    let dir = tempfile::tempdir().unwrap();
    let disc = gamecube_disc(SIZE);
    let mut donor = disc.clone();
    donor[0x50000..0x58000].fill(0x44);
    std::fs::write(dir.path().join("voice"), b"new voice").unwrap();
    let out = build(
        &[&disc, &donor],
        "
[[ops]]
take = 'files/b'
from = 1
[[ops]]
delete = 'files/c'
[[ops]]
add = 'files/d/sub/あ'
file = 'voice'
[[ops]]
add = 'files/e'
file = 'voice'
",
        dir.path(),
    )
    .unwrap();
    assert_eq!(out.len(), SIZE);
    assert_eq!(&out[0x50000..0x58000], &[0x44; 0x8000]);
    assert_eq!(&out[0x30000..0x42345], &disc[0x30000..0x42345]);
    let names = b"a\0b\0d\0sub\0\x82\xa0\0e\0";
    let size = 7 * 12 + names.len();
    assert_eq!(word(&out, 0x428), size);
    assert_eq!(word(&out, 0x42c), size);
    let table = &out[FST..FST + size];
    assert_eq!(&table[7 * 12..], names);
    let entries: Vec<_> = (0..7)
        .map(|i| {
            [
                word(table, i * 12),
                word(table, i * 12 + 4),
                word(table, i * 12 + 8),
            ]
        })
        .collect();
    assert_eq!(entries[0], [0x1000000, 0, 7]);
    assert_eq!(entries[3], [0x1000004, 0, 6]);
    assert_eq!(entries[4], [0x1000006, 3, 6]);
    for [_, offset, len] in &entries[5..] {
        assert_eq!(*offset % 0x8000, 0);
        assert_eq!(&out[*offset..*offset + *len], b"new voice");
    }
    assert!(build(&[&out], "", dir.path()).unwrap() == out);
}

#[test]
fn replacing_shared_bytes_keeps_the_other_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut disc = gamecube_disc(SIZE);
    disc[FST + 28..FST + 32].copy_from_slice(&0x30000u32.to_be_bytes());
    std::fs::write(dir.path().join("b"), b"replacement").unwrap();
    let out = build(&[&disc], "[[ops]]\nreplace='files/b'\nfile='b'", dir.path()).unwrap();
    assert_eq!(word(&out, FST + 16), 0x30000);
    assert_eq!(&out[0x30000..0x42345], &disc[0x30000..0x42345]);
    let offset = word(&out, FST + 28);
    assert_eq!(&out[offset..offset + 11], b"replacement");
}

#[test]
fn empty_files_do_not_point_at_the_header() {
    let dir = tempfile::tempdir().unwrap();
    let disc = gamecube_disc(SIZE);
    std::fs::write(dir.path().join("empty"), b"").unwrap();
    let out = build(
        &[&disc],
        "
[[ops]]
replace = 'files/a'
file = 'empty'
[[ops]]
add = 'files/e'
file = 'empty'
",
        dir.path(),
    )
    .unwrap();
    assert_eq!(word(&out, FST + 16), word(&disc, FST + 16));
    assert_eq!(word(&out, FST + 20), 0);
    let last = FST + (word(&out, FST + 8) - 1) * 12;
    assert_eq!(word(&out, last + 4), FST + word(&out, 0x428));
    assert_eq!(word(&out, last + 8), 0);
    assert!(build(&[&out], "", dir.path()).unwrap() == out);
}

#[test]
fn malformed_tables_invalid_paths_and_unplaceable_files_fail() {
    let dir = tempfile::tempdir().unwrap();
    let mut disc = gamecube_disc(SIZE);
    for at in [
        0x1c,
        0x424,
        0x428,
        FST + 8,
        FST + 12,
        FST + 16,
        FST + 20,
        0x10090,
    ] {
        let saved = disc[at];
        disc[at] = 0xff;
        assert!(build(&[&disc], "", dir.path()).is_err(), "{at:#x}");
        disc[at] = saved;
    }
    std::fs::write(dir.path().join("big"), vec![1; SIZE]).unwrap();
    assert!(matches!(
        build(&[&disc], "[[ops]]\nadd='files/new'\nfile='big'", dir.path()),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        build(
            &[&disc],
            "[[ops]]\nadd='sys/main.dol'\nfile='big'",
            dir.path()
        ),
        Err(Error::Recipe(_))
    ));
}

#[test]
fn a_growing_file_moves_and_streams_into_a_thin_ore() {
    let dir = tempfile::tempdir().unwrap();
    let disc = gamecube_disc(SIZE);
    std::fs::write(dir.path().join("large"), vec![0x34; 0x30000]).unwrap();
    let (layout, sources) = plan(
        &[&disc],
        "[[ops]]\nreplace='files/a'\nfile='large'",
        dir.path(),
    )
    .unwrap();
    let store = dir.path().join(ore_rs::STORE_DIR);
    let output = dir.path().join("edited.ore");
    ore_rs::create_store(&store, &Default::default()).unwrap();
    let options = ore_rs::Options::default();
    let mut batch = ore_rs::StoreBatch::open(&store, &options).unwrap();
    batch
        .compress_source(
            &mut alloy::Image::new(&layout, sources),
            "edited.iso",
            &output,
            &options,
            &|_, _, _| Ok(()),
            &mut |_| {},
        )
        .unwrap();
    batch.commit(&mut |_| {}).unwrap();
    let mut reader = ore_rs::Reader::open(&output).unwrap();
    let mut back = vec![0; SIZE];
    reader.read_at(0, &mut back).unwrap();
    // The tail after c is smaller than the gap between b and c.
    assert_eq!(word(&back, FST + 16), 0x140000);
    assert_eq!(word(&back, FST + 20), 0x30000);
    assert!(back[0x140000..0x170000].iter().all(|&b| b == 0x34));
    assert_eq!(&back[0x50000..0x58000], &disc[0x50000..0x58000]);
}
