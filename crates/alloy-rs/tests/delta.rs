//! OXYD known answers, composition, and conversion against the original
//! patch tools' fixtures.
use alloy::{Error, Extent, Layout, Recipe, Sources};
use sha1::{Digest, Sha1};
use std::io::Cursor;
use std::path::Path;

fn header(source: &[u8], target: &[u8]) -> Vec<u8> {
    let mut bytes = b"OXYD\x01\0\0\0".to_vec();
    for data in [source, target] {
        bytes.extend((data.len() as u64).to_le_bytes());
        bytes.extend(Sha1::digest(data));
    }
    bytes
}

fn copy(out: &mut Vec<u8>, offset: u64, len: u64) {
    out.push(0);
    out.extend(len.to_le_bytes());
    out.extend(offset.to_le_bytes());
}

fn literal(out: &mut Vec<u8>, b: &[u8]) {
    out.push(1);
    out.extend((b.len() as u64).to_le_bytes());
    out.extend(b);
}

fn sources(dir: &Path, source: &[u8]) -> Sources<'static> {
    Sources {
        inputs: vec![Box::new(Cursor::new(source.to_vec()))],
        payload: Some(dir.to_owned()),
    }
}

fn run(dir: &Path, source: &[u8], ops: &str) -> alloy::Result<(Layout, Vec<u8>)> {
    let recipe = Recipe::parse(
        &format!(
            "version = 1\nname = \"test\"\nplatform = \"bin\"\n[[inputs]]\nsha1 = \"{}\"\n{ops}",
            "0".repeat(40)
        ),
        Some(dir.to_owned()),
    )?;
    let mut inputs = sources(dir, source);
    let layout = alloy::layout(&recipe, &mut inputs, &[source.len() as u64], &mut |_| {})?;
    let mut target = vec![];
    inputs.stream(&layout.extents, |b| {
        target.extend(b);
        Ok(())
    })?;
    Ok((layout, target))
}

#[test]
fn copies_slice_an_earlier_delta_without_materializing_the_image() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = b"abcdefgh";
    let mid = b"efghXX!!!ab";
    let mut first = header(source, mid);
    copy(&mut first, 4, 4);
    literal(&mut first, b"XX");
    first.push(2);
    first.extend(3u64.to_le_bytes());
    first.push(b'!');
    copy(&mut first, 0, 2);
    std::fs::write(dir.join("a"), first).unwrap();
    let mut second = header(mid, b"hXX!!!aef");
    copy(&mut second, 3, 7);
    copy(&mut second, 0, 2);
    std::fs::write(dir.join("b"), second).unwrap();
    let (layout, bytes) = run(
        dir,
        source,
        "[[ops]]\nimage = \"a\"\n[[ops]]\nimage = \"b\"",
    )
    .unwrap();
    assert_eq!(bytes, b"hXX!!!aef");
    assert_eq!(
        layout.extents,
        [
            Extent::Input {
                input: 0,
                offset: 7,
                len: 1
            },
            Extent::Payload {
                file: "a".into(),
                offset: 90,
                len: 2
            },
            Extent::Fill { byte: b'!', len: 3 },
            Extent::Input {
                input: 0,
                offset: 0,
                len: 1
            },
            Extent::Input {
                input: 0,
                offset: 4,
                len: 2
            },
        ]
    );
}

#[test]
fn bad_sizes_offsets_hashes_and_records_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("bad");
    let source = b"abc";
    let mut valid = header(source, source);
    copy(&mut valid, 0, 3);
    let apply = |bytes: &[u8]| {
        std::fs::write(&path, bytes).unwrap();
        run(tmp.path(), source, "[[ops]]\nimage = \"bad\"")
    };
    assert!(apply(&valid).is_ok());
    for i in [0, 4, 8, 16, 36, 44, 64, 65, 73] {
        let mut bad = valid.clone();
        bad[i] ^= 0xff;
        assert!(apply(&bad).is_err(), "byte {i}");
    }
    for i in 0..valid.len() {
        assert!(apply(&valid[..i]).is_err());
    }
    let mut bad = valid.clone();
    bad.extend([0]);
    assert!(apply(&bad).is_err());
    let mut bad = valid.clone();
    bad[73..].fill(0xff);
    assert!(apply(&bad).is_err());
    let mut bad = valid.clone();
    bad[65..73].fill(0);
    assert!(apply(&bad).is_err());
    bad = valid;
    bad[16] ^= 1;
    assert!(matches!(apply(&bad), Err(Error::WrongSource(_))));
}

#[cfg(feature = "convert")]
#[test]
fn flips_and_xdelta3_fixtures_convert_and_compile() {
    for (tool, name) in [
        ("xps-rs", "patch.ips"),
        ("xps-rs", "patch.bps"),
        ("xdelta-rs", "plain.xdelta"),
        ("xdelta-rs", "lzma.xdelta"),
    ] {
        let data = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(tool)
            .join("tests/data");
        let tmp = tempfile::tempdir().unwrap();
        let delta = tmp.path().join("patch.delta");
        let patch = data.join(name);
        let source = data.join("source.bin");
        let mut progress = 0;
        alloy::convert::convert(&source, &patch, &delta, tmp.path(), &mut |n| progress += n)
            .unwrap();
        assert_eq!(progress, patch.metadata().unwrap().len());
        let (layout, target) = run(
            tmp.path(),
            &std::fs::read(source).unwrap(),
            "[[ops]]\nimage = \"patch.delta\"",
        )
        .unwrap();
        assert!(
            target == std::fs::read(data.join("target.bin")).unwrap(),
            "{name}"
        );
        assert!(
            layout
                .extents
                .iter()
                .any(|e| matches!(e, Extent::Input { .. }))
        );
        assert!(delta.metadata().unwrap().len() < target.len() as u64);
    }
}

#[cfg(feature = "convert")]
#[test]
fn overlapping_ips_records_runs_and_truncation_use_last_write() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let patch = dir.join("overlap.ips");
    let source = dir.join("source");
    std::fs::write(&source, b"abcdefghi").unwrap();
    std::fs::write(
        &patch,
        b"PATCH\0\0\x03\0\x04WXYZ\0\0\x01\0\0\0\x04!\0\0\x08\0\x03ABCEOF\0\0\x09",
    )
    .unwrap();
    let delta = dir.join("test.delta");
    alloy::convert::convert(&source, &patch, &delta, dir, &mut |_| {}).unwrap();
    let (_, bytes) = run(dir, b"abcdefghi", "[[ops]]\nimage = \"test.delta\"").unwrap();
    assert_eq!(bytes, b"a!!!!YZhA");
}

#[test]
fn image_before_tree_ops_and_deltas_on_romfs_and_exefs() {
    use test_support::ctr::card;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let input = card(&[(".code", vec![4; 512])], &[("file", b"1234".to_vec())]);
    let offset = input.files[0].1;
    let source = input.img;
    let mut image = source.clone();
    image[offset] = b'x';
    let mut patch = header(&source, &image);
    copy(&mut patch, 0, offset as u64);
    literal(&mut patch, b"x");
    copy(
        &mut patch,
        offset as u64 + 1,
        (source.len() - offset - 1) as u64,
    );
    std::fs::write(dir.join("image"), patch).unwrap();
    let mut patch = header(b"x234", b"x23YZ4");
    copy(&mut patch, 0, 3);
    literal(&mut patch, b"YZ");
    copy(&mut patch, 3, 1);
    std::fs::write(dir.join("text"), patch).unwrap();
    let mut patch = header(&[4; 512], &[8; 2048]);
    patch.push(2);
    patch.extend(2048u64.to_le_bytes());
    patch.push(8);
    std::fs::write(dir.join("code"), patch).unwrap();
    let recipe = Recipe::parse(
        &format!(
            r#"
        version=1
        name="patched"
        platform="3ds"
        [[inputs]]
        sha1="{}"
        [[ops]]
        delta="romfs/file"
        file="text"
        [[ops]]
        image="image"
        [[ops]]
        delta="exefs/.code"
        file="code"
    "#,
            "1".repeat(40)
        ),
        Some(dir.to_owned()),
    )
    .unwrap();
    let mut inputs = sources(dir, &source);
    let layout = alloy::layout(&recipe, &mut inputs, &[source.len() as u64], &mut |_| {}).unwrap();
    assert!(
        layout
            .extents
            .iter()
            .any(|e| matches!(e,Extent::Payload{file,..} if file=="image"))
    );
    assert!(
        layout
            .extents
            .iter()
            .any(|e| matches!(e,Extent::Input{offset:o,..} if *o==offset as u64+1))
    );
    let mut built = vec![];
    inputs
        .stream(&layout.extents, |b| {
            built.extend_from_slice(b);
            Ok(())
        })
        .unwrap();
    let mut readers = sources(dir, &built);
    let result = alloy::ctr::read_card(&mut readers, 0, built.len() as u64).unwrap();
    for (path, expected) in [
        ("romfs/file", b"x23YZ4".to_vec()),
        ("exefs/.code", vec![8; 2048]),
    ] {
        let mut bytes = vec![];
        readers
            .stream(&result.tree.files[path].layout().extents, |b| {
                bytes.extend_from_slice(b);
                Ok(())
            })
            .unwrap();
        assert_eq!(bytes, expected);
    }
    let h = &built[0x4200..0x4400];
    assert_eq!(
        Sha1::digest(&built[0x4400..0x4c00]),
        Sha1::digest([8; 2048])
    );
    assert_eq!(sha2::Sha256::digest([8; 2048])[..], h[0x1e0..]);
    assert_eq!(sha2::Sha256::digest(h)[..], built[0x41c0..0x41e0]);
}

#[cfg(feature = "cli")]
#[test]
fn cli_converts_a_patch_then_compiles_the_image_recipe() {
    use std::process::Command;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../xps-rs/tests/data");
    let source = data.join("source.bin");
    let payload = dir.join("translated");
    let binary = env!("CARGO_BIN_EXE_alloyrs");
    let first = Command::new(binary)
        .arg("-s")
        .arg(&source)
        .arg("-o")
        .arg(&payload)
        .arg(data.join("patch.bps"))
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let sha = Sha1::digest(std::fs::read(&source).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let recipe = dir.join("translated.toml");
    std::fs::write(&recipe,format!("version=1\nname=\"test\"\nplatform=\"bin\"\n[[inputs]]\nsha1=\"{sha}\"\n[[ops]]\nimage=\"patch.delta\"")).unwrap();
    let second = Command::new(binary)
        .arg("-s")
        .arg(source)
        .arg(&recipe)
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(
        std::fs::read(dir.join("translated.bin")).unwrap()
            == std::fs::read(data.join("target.bin")).unwrap()
    );
}

#[test]
fn generation_recovers_shifted_source_ranges_and_runs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source: Vec<u8> = (0..4096u32).flat_map(u32::to_le_bytes).collect();
    let mut target = b"intro".to_vec();
    target.extend_from_slice(&source[64..]);
    target.extend([0xff; 1024]);
    target.extend_from_slice(&source[..64]);
    target.extend(b"end");
    let a = dir.join("a");
    let b = dir.join("b");
    std::fs::write(&a, &source).unwrap();
    std::fs::write(&b, &target).unwrap();
    let mut count = 0;
    alloy::delta::generate(&a, &b, &dir.join("out"), &mut |n| count += n).unwrap();
    assert_eq!(count as usize, source.len() + target.len());
    let (layout, bytes) = run(dir, &source, "[[ops]]\nimage = \"out\"").unwrap();
    assert_eq!(bytes, target);
    assert!(matches!(
        layout.extents.as_slice(),
        [
            Extent::Payload { len: 5, .. },
            Extent::Input { offset: 64, .. },
            Extent::Fill {
                byte: 0xff,
                len: 1024
            },
            Extent::Input {
                offset: 0,
                len: 64,
                ..
            },
            Extent::Payload { len: 3, .. }
        ]
    ));
}

#[cfg(feature = "convert")]
#[test]
fn overlapping_bps_target_copies_resolve_back_to_the_source_or_a_fill() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = dir.join("source");
    let patch = dir.join("copy.bps");
    std::fs::write(&source, b"ab").unwrap();
    let convert = |instructions: &[u8], target: &[u8]| {
        let mut bytes = b"BPS1".to_vec();
        bytes.extend(instructions);
        bytes.extend(crc32fast::hash(b"ab").to_le_bytes());
        bytes.extend(crc32fast::hash(target).to_le_bytes());
        bytes.extend(crc32fast::hash(&bytes).to_le_bytes());
        std::fs::write(&patch, bytes).unwrap();
        alloy::convert::convert(&source, &patch, &dir.join("out"), dir, &mut |_| {}).unwrap();
        let (layout, result) = run(dir, b"ab", "[[ops]]\nimage = \"out\"").unwrap();
        assert_eq!(result, target);
        layout.extents
    };

    // Read "ab", copy four bytes from target offset 0, then repeat
    // the last byte twelve times from target offset 5.
    let extents = convert(
        &[0x82, 0x92, 0x80, 0x84, 0x8f, 0x80, 0xaf, 0x82],
        b"abababbbbbbbbbbbbb",
    );
    let pair = Extent::Input {
        input: 0,
        offset: 0,
        len: 2,
    };
    assert_eq!(
        extents,
        [
            pair.clone(),
            pair.clone(),
            pair.clone(),
            Extent::Fill {
                byte: b'b',
                len: 12
            }
        ]
    );

    // Repeating a short pattern 512 times would fragment the layout.
    let extents = convert(
        &[0x82, 0x02, 0x87, 0x80, 0x84, 0x7f, 0x9e, 0x80],
        &b"ab".repeat(513),
    );
    assert_eq!(extents.len(), 2);
    assert_eq!(extents[0], pair);
    assert!(matches!(extents[1], Extent::Payload { len: 1024, .. }));
}
