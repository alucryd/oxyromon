//! Small independent DVD and UMD fixtures with known sector addresses.
use std::io::Cursor;
use std::path::Path;

use alloy::{Error, Recipe, Sources};

const B: usize = 2048;
const PVD: usize = 16 * B;
const ROOT: usize = 20 * B;
const DATA: usize = ROOT + 68;
const REPLACE: &str = "[[ops]]\nreplace='DATA.BIN'\nfile='new'";

fn write(buf: &mut [u8], at: usize, n: u32) {
    buf[at..at + 4].copy_from_slice(&n.to_le_bytes());
    buf[at + 4..at + 8].copy_from_slice(&n.to_be_bytes());
}

fn number(buf: &[u8], at: usize) -> usize {
    let n = u32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
    assert_eq!(buf[at + 4..at + 8], n.to_be_bytes());
    n as usize
}

fn record(id: &[u8], sector: u32, length: u32, folder: bool) -> Vec<u8> {
    let len = (33 + id.len()).next_multiple_of(2);
    let mut r = vec![0; len];
    r[0] = len as u8;
    write(&mut r, 2, sector);
    write(&mut r, 10, length);
    r[18..25].copy_from_slice(&[108, 4, 1, 11, 0, 7, 0]);
    r[25] = if folder { 2 } else { 0 };
    r[28..32].copy_from_slice(&[1, 0, 0, 1]);
    r[32] = id.len() as u8;
    r[33..33 + id.len()].copy_from_slice(id);
    r
}

fn disc(platform: &str) -> Vec<u8> {
    let ps2 = platform == "ps2";
    let mut iso = vec![0; 32 * B];
    let p = &mut iso[PVD..];
    p[..7].copy_from_slice(b"\x01CD001\x01");
    p[B..B + 7].copy_from_slice(b"\xffCD001\x01");
    write(p, 80, 32);
    p[128..132].copy_from_slice(&[0, 8, 8, 0]);
    write(p, 132, 10);
    p[140] = 18;
    p[151] = 19;
    p[2 * B..2 * B + 10].copy_from_slice(&[1, 0, 20, 0, 0, 0, 1, 0, 0, 0]);
    p[3 * B..3 * B + 10].copy_from_slice(&[1, 0, 0, 0, 0, 20, 0, 1, 0, 0]);
    let data = record(if ps2 { b"DATA.BIN;1" } else { b"DATA.BIN" }, 22, 4, false);
    let marker = record(
        if ps2 {
            b"SYSTEM.CNF;1"
        } else {
            b"UMD_DATA.BIN"
        },
        21,
        32,
        false,
    );
    let size = if ps2 {
        68 + data.len() + marker.len()
    } else {
        B
    } as u32;
    let root = record(&[0], 20, size, true);
    p[156..190].copy_from_slice(&root);
    let dir = [root, record(&[1], 20, size, true), data, marker].concat();
    iso[ROOT..ROOT + dir.len()].copy_from_slice(&dir);
    if ps2 {
        iso[21 * B..21 * B + 5].copy_from_slice(b"BOOT2");
    }
    iso[22 * B..].fill(0xa7);
    iso
}

fn plan<'a>(
    platform: &str,
    inputs: &[&'a [u8]],
    ops: &str,
    dir: &Path,
) -> alloy::Result<(alloy::Layout, Sources<'a>)> {
    let recipe = Recipe::parse(
        &format!(
            "version=1\nname='test'\nplatform='{platform}'\n{}{}",
            format!("[[inputs]]\nsha1='{}'\n", "0".repeat(40)).repeat(inputs.len()),
            ops
        ),
        Some(dir.into()),
    )?;
    let builder = alloy::builder(&recipe)?;
    assert_eq!((builder.name.as_str(), builder.version), ("iso9660", 1));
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

fn build(platform: &str, inputs: &[&[u8]], ops: &str, dir: &Path) -> alloy::Result<Vec<u8>> {
    let (layout, mut sources) = plan(platform, inputs, ops, dir)?;
    let mut out = vec![];
    sources.stream(&layout.extents, |bytes| {
        out.extend_from_slice(bytes);
        Ok(())
    })?;
    Ok(out)
}

#[test]
fn unchanged_and_in_place_rebuilds_preserve_padding_and_unlisted_sectors() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("new"), [0x45; B]).unwrap();
    for platform in ["ps2", "psp"] {
        let mut iso = disc(platform);
        assert!(build(platform, &[&iso], "", dir.path()).unwrap() == iso);
        let out = build(platform, &[&iso], REPLACE, dir.path()).unwrap();
        write(&mut iso, DATA + 10, B as u32);
        iso[22 * B..23 * B].fill(0x45);
        assert!(out == iso);
    }
}

#[test]
fn directory_changes_rebuild_parent_links_and_both_path_tables() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("new"), b"new").unwrap();
    for platform in ["ps2", "psp"] {
        let iso = disc(platform);
        let mut donor = iso.clone();
        donor[22 * B..22 * B + 4].copy_from_slice(b"test");
        let out = build(
            platform,
            &[&iso, &donor],
            "
[[ops]]
delete='DATA.BIN'
[[ops]]
take='DATA.BIN'
from=1
to='MOD/EN/FILE.BIN'
",
            dir.path(),
        )
        .unwrap();
        assert_eq!(number(&out, PVD + 80), 37);
        assert_eq!(out.len(), 37 * B);
        assert_eq!(&out[32 * B..32 * B + 4], b"test");
        assert_eq!(number(&out, DATA + 2), 33);
        assert_eq!(number(&out, 33 * B + 34 + 2), 20);
        assert_eq!(number(&out, 33 * B + 68 + 2), 34);
        assert_eq!(number(&out, 34 * B + 34 + 2), 33);
        assert_eq!(number(&out, 34 * B + 68 + 2), 32);
        let id = 34 * B + 68 + 33;
        let name: &[u8] = if platform == "ps2" {
            b"FILE.BIN;1"
        } else {
            b"FILE.BIN"
        };
        assert_eq!(&out[id..id + out[id - 1] as usize], name);
        assert_eq!(number(&out, PVD + 132), 32);
        assert_eq!(out[PVD + 140..PVD + 144], 35u32.to_le_bytes());
        assert_eq!(out[PVD + 148..PVD + 152], 36u32.to_be_bytes());
        assert_eq!(&out[35 * B + 22..35 * B + 32], b"\x02\0\x22\0\0\0\x02\0EN");
        assert_eq!(&out[36 * B + 22..36 * B + 32], b"\x02\0\0\0\0\x22\0\x02EN");
        assert!(build(platform, &[&out], "", dir.path()).unwrap() == out);
        assert!(build(platform, &[&out], REPLACE, dir.path()).is_err());
    }
}

#[test]
fn expanding_the_root_moves_it_and_preserves_a_readable_tree() {
    let dir = tempfile::tempdir().unwrap();
    let iso = disc("ps2");
    let ops: String = (0..60)
        .map(|i| format!("[[ops]]\ntake='DATA.BIN'\nfrom=0\nto='FILE{i:02}.BIN'\n"))
        .collect();
    let out = build("ps2", &[&iso], &ops, dir.path()).unwrap();
    let root = number(&out, PVD + 158);
    assert_eq!(root, 92);
    assert!(number(&out, PVD + 166) > B);
    assert_eq!(number(&out, root * B + 2), root);
    assert_eq!(number(&out, root * B + 36), root);
    assert!(build("ps2", &[&out], "", dir.path()).unwrap() == out);
}

#[test]
fn aliases_and_data_beyond_the_primary_volume_are_protected() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("new"), b"new").unwrap();
    let mut iso = disc("ps2");
    write(&mut iso, DATA + 2, 21);
    let out = build("ps2", &[&iso], REPLACE, dir.path()).unwrap();
    assert_eq!(number(&out, DATA + 2), 32);
    assert_eq!(&out[21 * B..32 * B], &iso[21 * B..]);
    iso.resize(33 * B, 0x88);
    assert!(build("ps2", &[&iso], "", dir.path()).unwrap() == iso);
    assert!(matches!(
        build("ps2", &[&iso], REPLACE, dir.path()),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn invalid_records_and_wrong_platform_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let iso = disc("ps2");
    assert!(build("psp", &[&iso], "", dir.path()).is_err());
    for (at, value) in [
        (ROOT, 0),
        (ROOT + 34 + 33, 0),
        (PVD + 87, 31),
        (DATA, 33),
        (DATA + 25, 128),
        (DATA + 32, 255),
    ] {
        let mut bad = iso.clone();
        bad[at] = value;
        assert!(build("ps2", &[&bad], "", dir.path()).is_err(), "{at}");
    }
    for lba in [18, 20, 32] {
        let mut bad = iso.clone();
        write(&mut bad, DATA + 2, lba);
        assert!(build("ps2", &[&bad], "", dir.path()).is_err());
    }
}

#[test]
fn oversized_replacements_stream_into_a_thin_ore() {
    for platform in ["ps2", "psp"] {
        let dir = tempfile::tempdir().unwrap();
        let iso = disc(platform);
        std::fs::write(dir.path().join("new"), [0x45; B + 1]).unwrap();
        let (layout, sources) = plan(platform, &[&iso], REPLACE, dir.path()).unwrap();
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
        let mut back = vec![0; 34 * B];
        reader.read_at(0, &mut back).unwrap();
        assert_eq!(number(&back, DATA + 2), 32);
        assert_eq!(number(&back, DATA + 10), B + 1);
        assert_eq!(&back[22 * B..32 * B], &iso[22 * B..]);
        assert_eq!(&back[32 * B..33 * B + 1], &[0x45; B + 1]);
        assert!(back[33 * B + 1..].iter().all(|&b| b == 0));
    }
}

#[test]
fn delta_uses_the_file_added_by_an_earlier_operation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    std::fs::write(path.join("source"), b"source").unwrap();
    std::fs::write(path.join("target"), b"modified").unwrap();
    alloy::delta::generate(
        &path.join("source"),
        &path.join("target"),
        &path.join("edit.flux"),
        &mut |_| {},
    )
    .unwrap();
    let iso = disc("psp");
    let out = build(
        "psp",
        &[&iso],
        "
[[ops]]
add='EXTRA.BIN'
file='source'
[[ops]]
delta='EXTRA.BIN'
file='edit.flux'
",
        path,
    )
    .unwrap();
    assert_eq!(&out[32 * B..32 * B + 8], b"modified");
    assert!(build("psp", &[&out], "", path).unwrap() == out);
}

#[test]
fn a_diff_builds_the_mod_again() {
    for platform in ["ps2", "psp"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("new"), [0x45; 300]).unwrap();
        let iso = disc(platform);
        let (base, modded) = (dir.path().join("base"), dir.path().join("modded"));
        let image = build(platform, &[&iso], REPLACE, dir.path()).unwrap();
        std::fs::write(&base, &iso).unwrap();
        std::fs::write(&modded, &image).unwrap();
        let output = dir.path().join("recipe.toml");
        let options = alloy::Options::default();
        let recipe =
            alloy::diff(platform, &[&base], &modded, &output, options, &mut |_| {}).unwrap();
        assert_eq!(recipe.ops.len(), 1);
        let out = dir.path().join("out");
        alloy::compile(&recipe, &[&base], &out, &mut |_| {}).unwrap();
        assert!(std::fs::read(out).unwrap() == image);
    }
}
