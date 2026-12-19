use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use test_support::nds::{card, card_with};

use super::*;
use crate::layout::{ReadSeek, write};
use crate::recipe::Recipe;

fn sources(images: &[&[u8]], payload: Option<&Path>) -> Sources<'static> {
    Sources {
        inputs: images
            .iter()
            .map(|img| Box::new(Cursor::new(img.to_vec())) as Box<dyn ReadSeek>)
            .collect(),
        payload: payload.map(Path::to_path_buf),
    }
}

fn sha1(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    crate::layout::hex(&Sha1::digest(bytes))
}

/// The image `ops` make from `images`.
fn build(images: &[&[u8]], ops: &str, payload: Option<&Path>) -> crate::Result<Vec<u8>> {
    let inputs: String = images
        .iter()
        .map(|img| format!("[[inputs]]\nsha1 = \"{}\"\n", sha1(img)))
        .collect();
    let recipe = Recipe::parse(
        &format!("version = 1\nname = \"t\"\nplatform = \"nds\"\n{inputs}{ops}"),
        payload.map(Path::to_path_buf),
    )
    .unwrap();
    let mut sources = sources(images, payload);
    let lens: Vec<u64> = images.iter().map(|img| img.len() as u64).collect();
    let layout = crate::layout(&recipe, &mut sources, &lens, &mut |_| {})?;
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.nds");
    write(&layout, &mut sources, &output, &|_| Ok(()), &mut |_| {})?;
    Ok(std::fs::read(output).unwrap())
}

fn read(img: &[u8]) -> Card {
    read_card(&mut sources(&[img], None), 0, img.len() as u64).unwrap()
}

/// `img`'s files, by path, with their bytes.
fn files(img: &[u8]) -> BTreeMap<String, Vec<u8>> {
    read(img)
        .tree
        .files
        .into_iter()
        .map(|(path, data)| match data {
            Data::Input { offset, len, .. } => {
                (path, img[offset as usize..(offset + len) as usize].to_vec())
            }
            Data::Payload { .. } => unreachable!(),
        })
        .collect()
}

const FILES: &[(&str, &[u8])] = &[
    ("b.bin", &[1; 0x300]),
    ("A.bin", &[2; 0x10]),
    ("_c.bin", &[3; 0x41]),
    ("empty", &[]),
    ("snd/jp/Voice.sdat", &[4; 0x1000]),
    ("snd/en/voice.sdat", &[5; 0x900]),
    ("snd/en/end", &[]),
];

fn fnt_of(img: &[u8]) -> &[u8] {
    let (at, len) = (le32(img, 0x40) as usize, le32(img, 0x44) as usize);
    &img[at..at + len]
}

#[test]
fn compiling_without_ops_gives_the_card_back() {
    for fill in [0xFF, 0] {
        let img = card(3, FILES, fill, false);
        assert_eq!(build(&[&img], "", None).unwrap(), img);
    }
    let twl = card(0, FILES, 0xFF, true);
    assert_eq!(build(&[&twl], "", None).unwrap(), twl);
    // a trimmed card stays trimmed
    let full = card(1, FILES, 0xFF, false);
    let trimmed = full[..le32(&full, 0x80) as usize].to_vec();
    assert_eq!(build(&[&trimmed], "", None).unwrap(), trimmed);
    // ARM7 overlays, and every banner version
    for banner in [1, 2, 3, 0x103] {
        let img = card_with(2, 2, banner, FILES, 0xFF, false);
        assert_eq!(build(&[&img], "", None).unwrap(), img);
    }
    let img = card_with(1, 2, 0x103, FILES, 0xFF, false);
    let read = files(&img);
    assert_eq!(read[OVERLAYS7].len(), 2 * 32);
    assert_eq!(read["overlay/overlay_0002.bin"], vec![2; 0x82]);
}

#[test]
fn a_longer_file_moves_what_follows_onto_512_bytes() {
    let img = card(2, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("voice"), [6; 0x1234]).unwrap();
    let ops = "[[ops]]\nreplace = \"data/snd/en/voice.sdat\"\nfile = \"voice\"";
    let out = build(&[&img], ops, Some(dir.path())).unwrap();
    let mut want = files(&img);
    want.insert("data/snd/en/voice.sdat".into(), vec![6; 0x1234]);
    assert_eq!(files(&out), want);
    let card = read(&out);
    assert!(card.regions[1..].iter().all(|r| r.start % 0x200 == 0));
    assert_eq!(card.len, img.len() as u64);
    // the file data before its place is where it was; the FAT before it
    // is not, as it places the files after
    let Data::Input { offset, .. } = read(&img).tree.files["data/snd/en/voice.sdat"] else {
        unreachable!()
    };
    let banner = card.region(Role::Banner).unwrap();
    let from = (banner.start + banner.len) as usize;
    assert_eq!(out[from..offset as usize], img[from..offset as usize]);
    let (header, fat) = (
        card.header.len(),
        card.region(Role::Fat).unwrap().start as usize,
    );
    assert_eq!(out[header..fat], img[header..fat]);
}

#[test]
fn files_are_added_deleted_and_taken_from_another_card() {
    let base = card(1, FILES, 0xFF, false);
    let other = card(0, &[("jp/b.bin", &[7; 0x222])], 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("z"), [8; 0x30]).unwrap();
    let ops = "[[ops]]\ntake = \"data/jp/b.bin\"\nfrom = 1\nto = \"data/b.bin\"\n\
               [[ops]]\nadd = \"data/new/Z.bin\"\nfile = \"z\"\n\
               [[ops]]\ntake = \"data/snd/jp/Voice.sdat\"\nfrom = 0\nto = \"data/snd/en/voice.sdat\"\n\
               [[ops]]\ndelete = \"data/snd/jp/\"\n\
               [[ops]]\ndelete = \"data/_c.bin\"";
    let out = build(&[&base, &other], ops, Some(dir.path())).unwrap();
    let mut want = files(&base);
    want.insert("data/b.bin".into(), vec![7; 0x222]);
    want.insert("data/new/Z.bin".into(), vec![8; 0x30]);
    want.insert("data/snd/en/voice.sdat".into(), vec![4; 0x1000]);
    want.remove("data/snd/jp/Voice.sdat");
    want.remove("data/_c.bin");
    assert_eq!(files(&out), want);
    // the FNT a card of these files would have
    let fresh: Vec<(&str, &[u8])> = want
        .iter()
        .filter_map(|(path, bytes)| Some((path.strip_prefix("data/")?, bytes.as_slice())))
        .collect();
    assert_eq!(fnt_of(&out), fnt_of(&card(1, &fresh, 0xFF, false)));
    // the taken voice shares the data the deleted one had
    let card = read(&out);
    assert_eq!(
        card.tree.files["data/snd/en/voice.sdat"],
        read(&base).tree.files["data/snd/jp/Voice.sdat"]
    );
}

#[test]
fn files_with_the_same_data_share_it() {
    let img = card(0, FILES, 0xFF, false);
    let ops = "[[ops]]\ntake = \"data/b.bin\"\nfrom = 0\nto = \"data/copy.bin\"";
    let out = build(&[&img], ops, None).unwrap();
    let card = read(&out);
    assert_eq!(
        card.tree.files["data/b.bin"],
        card.tree.files["data/copy.bin"]
    );
    assert_eq!(card.used, read(&img).used);
}

#[test]
fn the_arm9_size_leaves_its_footer_out() {
    let img = card(1, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    let mut arm9 = vec![0xA9; 0x400];
    arm9.extend_from_slice(&FOOTER);
    arm9.extend_from_slice(&[0; 8]);
    std::fs::write(dir.path().join("arm9"), &arm9).unwrap();
    let out = build(
        &[&img],
        "[[ops]]\nreplace = \"arm9.bin\"\nfile = \"arm9\"",
        Some(dir.path()),
    )
    .unwrap();
    assert_eq!(le32(&out, 0x2C), 0x400);
    assert_eq!(files(&out)[ARM9], arm9);
    // one without a footer declares all of itself
    std::fs::write(dir.path().join("arm9"), [0xA9; 0x400]).unwrap();
    let out = build(
        &[&img],
        "[[ops]]\nreplace = \"arm9.bin\"\nfile = \"arm9\"",
        Some(dir.path()),
    )
    .unwrap();
    assert_eq!(le32(&out, 0x2C), 0x400);
    assert_eq!(files(&out)[ARM9], [0xA9; 0x400]);
}

#[test]
fn a_card_that_outgrows_its_capacity_doubles_it() {
    let img = card(0, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("big"), vec![9; img.len()]).unwrap();
    let out = build(
        &[&img],
        "[[ops]]\nadd = \"data/big\"\nfile = \"big\"",
        Some(dir.path()),
    )
    .unwrap();
    assert_eq!(out[0x14], img[0x14] + 1);
    assert_eq!(out.len(), 2 * img.len());
    assert_eq!(files(&out)["data/big"], vec![9; img.len()]);
}

#[test]
fn what_v1_can_t_build_is_refused() {
    let img = card(1, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("x"), b"x").unwrap();
    for ops in [
        "[[ops]]\ndelete = \"arm9.bin\"",
        "[[ops]]\ndelete = \"overlay/overlay_0000.bin\"",
        "[[ops]]\nadd = \"extra.bin\"\nfile = \"x\"",
        "[[ops]]\nadd = \"y7.bin\"\nfile = \"x\"",
        "[[ops]]\nadd = \"overlay/overlay_0001.bin\"\nfile = \"x\"",
    ] {
        assert!(
            matches!(
                build(&[&img], ops, Some(dir.path())),
                Err(Error::Unsupported(_))
            ),
            "{ops}"
        );
    }
    let twl = card(0, FILES, 0xFF, true);
    let ops = "[[ops]]\nreplace = \"data/b.bin\"\nfile = \"x\"";
    assert!(matches!(
        build(&[&twl], ops, Some(dir.path())),
        Err(Error::Unsupported(_))
    ));
    let mut bad = img.clone();
    bad[0] ^= 1;
    assert!(matches!(
        build(&[&bad], "", None),
        Err(Error::BadMagic { .. })
    ));
    // a capacity past what a shift can hold, and a card without a FAT
    let resign = |mut img: Vec<u8>| {
        let crc = test_support::nds::crc16(&img[..0x15E]);
        img[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        img
    };
    let mut huge = img.clone();
    huge[0x14] = 0x40;
    assert!(matches!(
        build(&[&resign(huge)], "", None),
        Err(Error::Corrupt(_))
    ));
    let mut no_fat = img.clone();
    no_fat[0x4C..0x50].fill(0);
    assert!(matches!(
        build(&[&resign(no_fat)], "", None),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn names_past_ascii_read_as_latin_1() {
    assert_eq!(name(&[0x82, 0x91, b'a']).unwrap(), "\u{82}\u{91}a");
    assert_eq!(name_bytes("\u{82}\u{91}a").unwrap(), [0x82, 0x91, b'a']);
    assert!(name_bytes("\u{3042}").is_err());
    assert!(name_bytes("a\0b").is_err());
    assert!(name(b"..").is_err());
}

#[test]
fn a_crafted_fnt_cannot_name_a_file_twice() {
    // snd/jp, folder 3, numbered from snd/en's first file, folder 2's
    let mut img = card(0, FILES, 0xFF, false);
    let at = le32(&img, 0x40) as usize;
    img.copy_within(at + 20..at + 22, at + 28);
    assert!(matches!(
        read_card(&mut sources(&[&img], None), 0, img.len() as u64),
        Err(Error::Corrupt(_))
    ));
}
