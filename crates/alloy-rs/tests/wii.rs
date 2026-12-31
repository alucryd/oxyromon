//! Compare complete ISOs with the independent synthetic Wii writer.
use std::io::Cursor;
use std::path::Path;

use alloy::{Options, Recipe, Sources};
use test_support::gcwii::{COMMON_KEY, WII_PARTITION, edited_wii_disc, wii_disc};

fn build(disc: &[u8], keys: &[[u8; 16]], ops: &str, dir: &Path) -> alloy::Result<Vec<u8>> {
    let recipe = Recipe::parse(
        &format!(
            "version=1\nname='test'\nplatform='wii'\nbuilder={{name='wii', version=1}}\n[[inputs]]\nsha1='{}'\n{ops}",
            "0".repeat(40)
        ),
        Some(dir.into()),
    )?;
    let mut sources = Sources {
        inputs: vec![Box::new(Cursor::new(disc))],
        payload: recipe.payload.clone(),
    };
    let layout = alloy::layout_with_options(
        &recipe,
        &mut sources,
        &[disc.len() as u64],
        &mut |_| {},
        Options {
            wii_keys: keys,
            scratch_dir: Some(dir),
            ..Options::default()
        },
    )?;
    let mut bytes = vec![];
    sources.stream(&layout.extents, |b| {
        bytes.extend_from_slice(b);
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
fn unchanged_preserves_even_a_hash_exception() {
    let disc = wii_disc();
    let tmp = tempfile::tempdir().unwrap();
    let bytes = build(&disc, &[COMMON_KEY], "", tmp.path()).unwrap();
    compare(&bytes, &disc);
}

#[test]
fn replacement_rehashes_only_the_first_group_and_its_h3_entry() {
    // An update partition listed first, with DATA in the second table.
    let with_update = |mut image: Vec<u8>| {
        let update = (image.len() - 0x100000) as u32;
        image[0x40008..0x4000c].copy_from_slice(&1u32.to_be_bytes());
        image[0x4000c..0x40010].copy_from_slice(&(0x40028u32 / 4).to_be_bytes());
        image.copy_within(0x40020..0x40028, 0x40028);
        image[0x40020..0x40024].copy_from_slice(&(update / 4).to_be_bytes());
        image[0x40024..0x40028].copy_from_slice(&1u32.to_be_bytes());
        image
    };
    let disc = with_update(wii_disc());
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("b"), vec![0x67; 0x8000]).unwrap();
    let bytes = build(
        &disc,
        &[[0; 16], COMMON_KEY],
        "[[ops]]\nreplace='files/b'\nfile='b'",
        tmp.path(),
    )
    .unwrap();
    let expected = edited_wii_disc(&[0], |plain| plain[0x50000..0x58000].fill(0x67));
    compare(&bytes, &with_update(expected));
}

#[test]
fn addition_uses_word_offsets_and_rehashes_the_partial_final_group() {
    let disc = wii_disc();
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("d"), vec![0xa7; 0x2b0000]).unwrap();
    let bytes = build(
        &disc,
        &[COMMON_KEY],
        "[[ops]]\nadd='files/d'\nfile='d'",
        tmp.path(),
    )
    .unwrap();
    let expected = edited_wii_disc(&[0, 1, 2], |plain| {
        plain[0x428..0x42c].copy_from_slice(&(68u32 / 4).to_be_bytes());
        plain[0x20008..0x2000c].copy_from_slice(&5u32.to_be_bytes());
        plain[0x20030..0x20034].copy_from_slice(&6u32.to_be_bytes());
        plain[0x20034..0x20038].copy_from_slice(&(0x140000u32 / 4).to_be_bytes());
        plain[0x20038..0x2003c].copy_from_slice(&0x2b0000u32.to_be_bytes());
        plain[0x2003c..0x20044].copy_from_slice(b"a\0b\0c\0d\0");
        plain[0x140000..0x3f0000].fill(0xa7);
    });
    compare(&bytes, &expected);
    compare(
        &build(&bytes, &[COMMON_KEY], "", tmp.path()).unwrap(),
        &bytes,
    );
}

#[test]
fn an_empty_addition_points_past_the_table() {
    let disc = wii_disc();
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("d"), b"").unwrap();
    let bytes = build(
        &disc,
        &[COMMON_KEY],
        "[[ops]]\nadd='files/d'\nfile='d'",
        tmp.path(),
    )
    .unwrap();
    let expected = edited_wii_disc(&[0], |plain| {
        plain[0x428..0x42c].copy_from_slice(&(68u32 / 4).to_be_bytes());
        plain[0x20008..0x2000c].copy_from_slice(&5u32.to_be_bytes());
        plain[0x20030..0x20034].copy_from_slice(&6u32.to_be_bytes());
        plain[0x20034..0x20038].copy_from_slice(&((0x20000u32 + 68) / 4).to_be_bytes());
        plain[0x20038..0x2003c].fill(0);
        plain[0x2003c..0x20044].copy_from_slice(b"a\0b\0c\0d\0");
    });
    compare(&bytes, &expected);
}

#[test]
fn bad_keys_tables_and_ranges_are_rejected() {
    let mut disc = wii_disc();
    let tmp = tempfile::tempdir().unwrap();
    for keys in [&[][..], &[[0; 16]][..]] {
        assert!(matches!(
            build(&disc, keys, "", tmp.path()),
            Err(alloy::Error::WrongSource(_))
        ));
    }
    for at in [
        0x18,
        0x60,
        0x40000,
        0x40004,
        0x40020,
        0x40024,
        WII_PARTITION + 0x2b4,
        WII_PARTITION + 0x2b8,
        WII_PARTITION + 0x2bc,
    ] {
        let save = disc[at];
        disc[at] = 0xff;
        assert!(
            build(&disc, &[COMMON_KEY], "", tmp.path()).is_err(),
            "{at:#x}"
        );
        disc[at] = save;
    }
}

#[cfg(feature = "cli")]
#[test]
fn cli_uses_a_local_key_file_and_writes_an_iso() {
    use sha1::{Digest, Sha1};
    use std::{fs, process::Command};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let disc = wii_disc();
    fs::write(dir.join("source.iso"), &disc).unwrap();
    fs::write(dir.join("keys.txt"), "11".repeat(16)).unwrap();
    let sha1 = Sha1::digest(&disc)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    fs::write(
        dir.join("game.toml"),
        format!("version=1\nname='game'\nplatform='wii'\n[[inputs]]\nsha1='{sha1}'"),
    )
    .unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_alloyrs"))
        .current_dir(dir)
        .args(["--keys", "keys.txt", "-s", "source.iso", "game.toml"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    compare(&fs::read(dir.join("game.iso")).unwrap(), &disc);
}
