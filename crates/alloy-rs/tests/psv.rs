//! Known answers from test-support's independent exFAT writer.
use std::io::Cursor;
use std::path::Path;

use alloy::{Error, Recipe, Sources};
use sha2::{Digest, Sha256};
use test_support::vita::{blackfin, card, game_card, psv, vci};

fn build(images: &[&[u8]], ops: &str, dir: &Path) -> alloy::Result<Vec<u8>> {
    let inputs = format!("[[inputs]]\nsha1='{}'\n", "0".repeat(40)).repeat(images.len());
    let recipe = Recipe::parse(
        &format!("version=1\nname='test'\nplatform='vita'\n{inputs}{ops}"),
        Some(dir.into()),
    )?;
    let builder = alloy::builder(&recipe)?;
    assert_eq!((builder.name.as_str(), builder.version), ("psv", 1));
    let mut sources = Sources {
        inputs: vec![],
        payload: recipe.payload.clone(),
    };
    let mut lens = vec![];
    for image in images {
        sources.inputs.push(Box::new(Cursor::new(*image)));
        lens.push(image.len() as u64);
    }
    let layout = alloy::layout(&recipe, &mut sources, &lens, &mut |_| {})?;
    let mut bytes = vec![];
    sources.stream(&layout.extents, |chunk| {
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(bytes)
}

fn compare(actual: &[u8], expected: &[u8]) {
    assert_eq!(actual.len(), expected.len());
    assert_eq!(
        actual.iter().zip(expected).position(|(a, b)| a != b),
        None,
        "first differing byte"
    );
}

#[test]
fn no_op_preserves_all_dump_shapes_and_uninitialised_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let raw = card().img;
    for dump in [blackfin(&raw), psv(&raw, b"PSV\0"), vci(&raw, 4096), raw] {
        compare(&build(&[&dump], "", tmp.path()).unwrap(), &dump);
    }
}

#[test]
fn a_take_across_formats_rewrites_the_fragmented_target_only() {
    let tmp = tempfile::tempdir().unwrap();
    let mut expected = card().img;
    let data: Vec<_> = (0..70000).map(|i| (i % 251) as u8).collect();
    let donor = vci(&game_card(&[("voice".into(), data.clone())]).img, 1024);
    let out = build(
        &[&expected, &donor],
        "[[ops]]\ntake='voice'\nfrom=1\nto='app/TEST00001/data.bin'",
        tmp.path(),
    )
    .unwrap();
    for (cluster, bytes) in [9, 11, 13].into_iter().zip(data.chunks(32768)) {
        let start = 0x10000 + (cluster - 2) * 32768;
        expected[start..start + bytes.len()].copy_from_slice(bytes);
    }
    compare(&out, &expected);
}

#[test]
fn resizing_updates_the_entry_set_and_hashes_the_entire_psv_body() {
    let tmp = tempfile::tempdir().unwrap();
    let dump = |bytes| {
        let mut img = game_card(&[("app/TEST00001/音声.bin".into(), bytes)]).img;
        img.extend([0x35; 1024]);
        psv(&img, b"PSV\0")
    };
    let original = dump(vec![0x11; 16]);
    let data = vec![0x37; 1000];
    std::fs::write(tmp.path().join("voice"), &data).unwrap();
    let mut expected = dump(data);
    let hash = Sha256::digest(&expected[512..]);
    expected[0x40..0x60].copy_from_slice(&hash);
    let out = build(
        &[&original],
        "[[ops]]\nreplace='app/TEST00001/音声.bin'\nfile='voice'",
        tmp.path(),
    )
    .unwrap();
    compare(&out, &expected);
}

#[test]
fn delta_reads_zeros_after_valid_length() {
    let tmp = tempfile::tempdir().unwrap();
    let base = card();
    let (_, save) = base
        .files
        .iter()
        .find(|(path, _)| path.ends_with("/save.dat"))
        .unwrap();
    let source = tmp.path().join("original");
    let target = tmp.path().join("new");
    std::fs::write(&source, save).unwrap();
    let mut changed = save.clone();
    changed[5999] = 0xff;
    std::fs::write(&target, &changed).unwrap();
    alloy::delta::generate(&source, &target, &tmp.path().join("edit.flux"), &mut |_| {}).unwrap();
    let out = build(
        &[&base.img],
        "[[ops]]\ndelta='app/TEST00001/save.dat'\nfile='edit.flux'",
        tmp.path(),
    )
    .unwrap();
    let start = 0x10000 + 14 * 32768;
    compare(&out[start..start + 6000], &changed);
    compare(&build(&[&out], "", tmp.path()).unwrap(), &out);
}

#[test]
fn rejects_pfs_edits_on_either_side_and_changes_to_cluster_count() {
    let tmp = tempfile::tempdir().unwrap();
    let plain = game_card(&[("app/T/a".into(), vec![1; 10])]).img;
    let protected = game_card(&[
        ("app/T/a".into(), vec![2; 10]),
        ("app/T/sce_pfs/files.db".into(), vec![1; 40]),
    ])
    .img;
    compare(&build(&[&protected], "", tmp.path()).unwrap(), &protected);
    for inputs in [[&plain[..], &protected[..]], [&protected[..], &plain[..]]] {
        let result = build(&inputs, "[[ops]]\ntake='app/T/a'\nfrom=1", tmp.path());
        assert!(matches!(result, Err(Error::Unsupported(message)) if message.contains("PFS")));
    }
    std::fs::write(tmp.path().join("big"), vec![1; 32769]).unwrap();
    assert!(matches!(
        build(
            &[&plain],
            "[[ops]]\nreplace='app/T/a'\nfile='big'",
            tmp.path()
        ),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn a_title_whose_name_starts_like_a_protected_one_is_editable() {
    let tmp = tempfile::tempdir().unwrap();
    let image = |byte| {
        game_card(&[
            ("app/T/a".into(), vec![2; 10]),
            ("app/T/sce_pfs/files.db".into(), vec![1; 40]),
            ("app/TEST/a".into(), vec![byte; 10]),
        ])
        .img
    };
    std::fs::write(tmp.path().join("a"), [4; 10]).unwrap();
    let out = build(
        &[&image(3)],
        "[[ops]]\nreplace='app/TEST/a'\nfile='a'",
        tmp.path(),
    )
    .unwrap();
    compare(&out, &image(4));
}

#[test]
fn corrupt_entry_sets_and_cross_linked_clusters_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let mut raw = card().img;
    raw[0x10000 + 3 * 32768 + 2] ^= 1;
    assert!(matches!(
        build(&[&raw], "", tmp.path()),
        Err(Error::Corrupt(_))
    ));
    let clean = card().img;
    assert!(matches!(
        build(
            &[&clean, &raw],
            "[[ops]]\ntake='app/TEST00001/eboot.bin'\nfrom=1",
            tmp.path()
        ),
        Err(Error::Corrupt(_))
    ));
    let mut raw = clean;
    // data.bin's chain now runs through param.sfo's cluster.
    let at = 0x8000 + 24 * 512 + 11 * 4;
    raw[at..at + 4].copy_from_slice(&10u32.to_le_bytes());
    assert!(matches!(
        build(&[&raw], "", tmp.path()),
        Err(Error::Corrupt(_))
    ));
}
