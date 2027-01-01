//! Edit synthetic Switch games, every hash and name of the result checked by
//! the fixtures' own reader.
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use alloy::{Error, Options, Recipe, Sources};
use sha2::{Digest, Sha256};
use test_support::switch::{KEYS, XCI_PADDING, check_game, game, keys};
use test_support::wiiu::noise;

type Files<'a> = Vec<(&'a str, Vec<u8>)>;

fn build(images: &[&[u8]], ops: &str, dir: &Path) -> alloy::Result<Vec<u8>> {
    let inputs = format!("[[inputs]]\nsha1='{}'\n", "0".repeat(40)).repeat(images.len());
    let recipe = Recipe::parse(
        &format!(
            "version=1\nname='test'\nplatform='switch'\nbuilder={{name='hac', version=1}}\n{inputs}{ops}"
        ),
        Some(dir.into()),
    )?;
    let mut sources = Sources {
        inputs: Vec::new(),
        payload: recipe.payload.clone(),
    };
    for image in images {
        sources.inputs.push(Box::new(Cursor::new(*image)));
    }
    let lens: Vec<u64> = images.iter().map(|image| image.len() as u64).collect();
    let keys = alloy::hac::Keys::from_str(KEYS, false).unwrap();
    let options = Options {
        switch_keys: Some(&keys),
        scratch_dir: Some(dir),
        ..Options::default()
    };
    let layout = alloy::layout_with_options(&recipe, &mut sources, &lens, &mut |_| {}, options)?;
    let mut bytes = vec![];
    sources.stream(&layout.extents, |b| {
        bytes.extend_from_slice(b);
        Ok(())
    })?;
    Ok(bytes)
}

fn files() -> (Files<'static>, Files<'static>) {
    (
        vec![
            ("main", noise(9000, 1)),
            ("main.npdm", noise(700, 2)),
            ("rtld", noise(300, 3)),
        ],
        vec![
            ("sound/jp/voice", noise(200_000, 4)),
            ("sound/en/voice", noise(100_000, 5)),
            ("text", noise(5000, 6)),
            ("empty", Vec::new()),
        ],
    )
}

fn sample(card: bool) -> Vec<u8> {
    let (exefs, romfs) = files();
    fn slices<'a>(files: &'a Files) -> Vec<(&'a str, &'a [u8])> {
        files.iter().map(|(name, data)| (*name, &**data)).collect()
    }
    game(&slices(&exefs), &slices(&romfs), card)
}

fn check(image: &[u8]) -> BTreeMap<String, [u8; 32]> {
    let mut files = check_game(&mut |at, len| image[at..at + len].to_vec(), &keys());
    files.retain(|path, _| !path.ends_with(".cnmt"));
    files
}

/// `ID` in `ops` stands for the program NCA's name.
fn with_id(image: &[u8], ops: &str) -> String {
    let start = image.windows(4).position(|w| w == b".nca").unwrap() - 32;
    let name = std::str::from_utf8(&image[start..start + 36]).unwrap();
    ops.replace("ID", name)
}

/// `ops` on an NSP and an XCI give the files `edits` say, None deleted.
fn edit(ops: &str, payload: &[(&str, Vec<u8>)], edits: &[(&str, Option<Vec<u8>>)]) {
    let tmp = tempfile::tempdir().unwrap();
    for (name, data) in payload {
        std::fs::write(tmp.path().join(name), data).unwrap();
    }
    for card in [false, true] {
        let base = sample(card);
        let mut wanted = check(&base);
        for (path, data) in edits {
            match data {
                Some(data) => wanted.insert((*path).into(), Sha256::digest(data).into()),
                None => wanted.remove(*path),
            };
        }
        let bytes = build(&[&base], &with_id(&base, ops), tmp.path()).unwrap();
        assert!(check(&bytes) == wanted, "card: {card}");
        // Built again, from what it gave.
        assert!(build(&[&bytes], "", tmp.path()).unwrap() == bytes);
        std::fs::write(tmp.path().join("again"), noise(300_000, 9)).unwrap();
        let ops = with_id(&bytes, "[[ops]]\nreplace='ID/romfs/text'\nfile='again'");
        let bytes = build(&[&bytes], &ops, tmp.path()).unwrap();
        wanted.insert(
            "romfs/text".into(),
            Sha256::digest(noise(300_000, 9)).into(),
        );
        assert!(check(&bytes) == wanted, "again, card: {card}");
        if card {
            // The padding gives way first.
            let grown = bytes.len().saturating_sub(base.len());
            assert!(grown == 0 || bytes.len() > base.len() - XCI_PADDING);
        }
    }
}

#[test]
fn unchanged_images_come_back_byte_for_byte() {
    let tmp = tempfile::tempdir().unwrap();
    for card in [false, true] {
        let base = sample(card);
        let read = check(&base);
        let (exefs, romfs) = files();
        assert_eq!(read.len(), exefs.len() + romfs.len());
        for (folder, files) in [("exefs", exefs), ("romfs", romfs)] {
            for (name, data) in files {
                assert_eq!(
                    read[&format!("{folder}/{name}")][..],
                    Sha256::digest(data)[..]
                );
            }
        }
        assert!(build(&[&base], "", tmp.path()).unwrap() == base);
    }
}

#[test]
fn a_file_that_fits_changes_its_blocks_alone() {
    let small = noise(4000, 10);
    let ops = "[[ops]]\nreplace='ID/romfs/text'\nfile='a'";
    let payload = [("a", small.clone())];
    edit(ops, &payload, &[("romfs/text", Some(small.clone()))]);

    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("a"), small).unwrap();
    let base = sample(false);
    let bytes = build(&[&base], &with_id(&base, ops), tmp.path()).unwrap();
    assert_eq!(bytes.len(), base.len());
    let changed = (bytes.chunks(0x200).zip(base.chunks(0x200)))
        .filter(|(a, b)| a != b)
        .count();
    // Its text, its table, five levels, both NCA headers, and the CNMT
    assert!(changed < 60, "{changed} sectors changed");
}

#[test]
fn files_that_grow_move_and_so_does_the_exefs() {
    let (voice, main) = (noise(900_000, 11), noise(70_000, 12));
    edit(
        "[[ops]]\nreplace='ID/romfs/sound/en/voice'\nfile='a'\n[[ops]]\nreplace='ID/exefs/main'\nfile='b'",
        &[("a", voice.clone()), ("b", main.clone())],
        &[
            ("romfs/sound/en/voice", Some(voice.clone())),
            ("exefs/main", Some(main.clone())),
        ],
    );
    // Enough for a second block of level 5's hashes, over 8 MiB
    let big = noise(9 << 20, 13);
    edit(
        "[[ops]]\nreplace='ID/romfs/text'\nfile='a'",
        &[("a", big.clone())],
        &[("romfs/text", Some(big.clone()))],
    );
    // An ExeFS larger than the RomFS makes that one move
    edit(
        "[[ops]]\nreplace='ID/exefs/main'\nfile='a'",
        &[("a", big.clone())],
        &[("exefs/main", Some(big.clone()))],
    );
}

#[test]
fn files_are_added_deleted_and_taken() {
    let (_, romfs) = files();
    let new = noise(33_000, 14);
    edit(
        "[[ops]]\ntake='ID/romfs/sound/jp/'\nfrom=0\nto='ID/romfs/sound/en/'\n\
         [[ops]]\ndelete='ID/romfs/sound/jp/'\n\
         [[ops]]\nadd='ID/romfs/new/deep/file'\nfile='a'\n\
         [[ops]]\nadd='ID/exefs/subsdk0'\nfile='a'\n\
         [[ops]]\ndelete='ID/exefs/rtld'",
        &[("a", new.clone())],
        &[
            ("romfs/sound/en/voice", Some(romfs[0].1.clone())),
            ("romfs/sound/jp/voice", None),
            ("romfs/new/deep/file", Some(new.clone())),
            ("exefs/subsdk0", Some(new.clone())),
            ("exefs/rtld", None),
        ],
    );
    edit(
        "[[ops]]\ndelete='ID/romfs/empty'\n[[ops]]\nreplace='ID/romfs/text'\nfile='a'",
        &[("a", Vec::new())],
        &[("romfs/empty", None), ("romfs/text", Some(Vec::new()))],
    );
}

#[test]
fn files_cross_from_a_card_to_an_nsp() {
    let tmp = tempfile::tempdir().unwrap();
    let (nsp, card) = (sample(false), sample(true));
    let other = with_id(&card, "take='ID/exefs/main'\nfrom=1\n");
    let ops = format!("[[ops]]\n{other}{}", with_id(&nsp, "to='ID/romfs/text'"));
    let bytes = build(&[&nsp, &card], &ops, tmp.path()).unwrap();
    let mut wanted = check(&nsp);
    wanted.insert("romfs/text".into(), wanted["exefs/main"]);
    assert!(check(&bytes) == wanted);
}

#[test]
fn what_it_cannot_build_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("a"), b"a").unwrap();
    for base in [sample(false), sample(true)] {
        for op in [
            "add='ID/new'\nfile='a'",
            "add='new.nca/romfs/a'\nfile='a'",
            "add='ID/exefs/folder/a'\nfile='a'",
            "delete='ID/exefs/'",
        ] {
            let ops = with_id(&base, &format!("[[ops]]\n{op}"));
            let result = build(&[&base], &ops, tmp.path());
            assert!(matches!(result, Err(Error::Unsupported(_))), "{op}");
        }
        // Damage is an error or goes unread, never a panic.
        let ops = with_id(&base, "[[ops]]\nreplace='ID/romfs/text'\nfile='a'");
        let head = (0..0x400).chain(0x1100..0x1160).chain(0x10000..0x10400);
        for at in head.step_by(3) {
            let mut damaged = base.clone();
            damaged[at] ^= 0xFF;
            let _ = build(&[&damaged], &ops, tmp.path());
        }
    }
    // Without keys, or with a card its header says is full
    let base = sample(true);
    let recipe = format!(
        "version=1\nname='a'\nplatform='switch'\n[[inputs]]\nsha1='{}'",
        "0".repeat(40)
    );
    let recipe = Recipe::parse(&recipe, None).unwrap();
    let mut sources = Sources {
        inputs: vec![Box::new(Cursor::new(&base))],
        payload: None,
    };
    let result = alloy::layout(&recipe, &mut sources, &[base.len() as u64], &mut |_| {});
    assert!(matches!(result, Err(Error::WrongSource(_))));
}

/// Patching the whole image reads none of its files.
#[test]
fn an_image_recipe_needs_no_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let base = sample(false);
    let (source, patch) = (tmp.path().join("base"), tmp.path().join("patch.ips"));
    std::fs::write(&source, &base).unwrap();
    std::fs::write(&patch, b"PATCH\0\0\x03\0\x01!EOF").unwrap();
    let delta = tmp.path().join("patch.flux");
    alloy::convert::convert(&source, &patch, &delta, tmp.path(), &mut |_| {}).unwrap();
    let mut wanted = base.clone();
    wanted[3] = b'!';

    for builder in ["", "builder={name='hac', version=1}\n"] {
        let recipe = Recipe::parse(
            &format!(
                "version=1\nname='a'\nplatform='switch'\n{builder}[[inputs]]\nsha1='{}'\n\
                 [[ops]]\nimage='patch.flux'",
                "0".repeat(40)
            ),
            Some(tmp.path().into()),
        )
        .unwrap();
        let mut sources = Sources {
            inputs: vec![Box::new(Cursor::new(&base))],
            payload: recipe.payload.clone(),
        };
        let layout =
            alloy::layout(&recipe, &mut sources, &[base.len() as u64], &mut |_| {}).unwrap();
        let mut bytes = vec![];
        sources
            .stream(&layout.extents, |b| {
                bytes.extend_from_slice(b);
                Ok(())
            })
            .unwrap();
        assert!(bytes == wanted, "{builder}");
    }
}
