use std::io::Cursor;
use std::path::Path;

use sha2::{Digest, Sha256};
use test_support::ctr::card;

use super::*;
use crate::layout::{Layout, write};
use crate::recipe::Recipe;

fn sources(images: &[&[u8]], payload: Option<&Path>) -> Sources<'static> {
    Sources {
        inputs: images
            .iter()
            .map(|img| Box::new(Cursor::new(img.to_vec())) as Box<dyn crate::layout::ReadSeek>)
            .collect(),
        payload: payload.map(Path::to_path_buf),
    }
}

fn sha1(bytes: &[u8]) -> String {
    use sha1::Sha1;
    crate::layout::hex(&Sha1::digest(bytes))
}

fn recipe(images: &[&[u8]], ops: &str, payload: Option<&Path>) -> Recipe {
    let inputs: String = images
        .iter()
        .map(|img| format!("[[inputs]]\nsha1 = \"{}\"\n", sha1(img)))
        .collect();
    Recipe::parse(
        &format!("version = 1\nname = \"t\"\nplatform = \"3ds\"\n{inputs}{ops}"),
        payload.map(Path::to_path_buf),
    )
    .unwrap()
}

/// The image `ops` make from `images`.
fn build(images: &[&[u8]], ops: &str, payload: Option<&Path>) -> crate::Result<Vec<u8>> {
    let recipe = recipe(images, ops, payload);
    let mut sources = sources(images, payload);
    let lens: Vec<u64> = images.iter().map(|img| img.len() as u64).collect();
    let layout = crate::layout(&recipe, &mut sources, &lens, &mut |_| {})?;
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.3ds");
    let hashes = write(&layout, &mut sources, &output, &|_| Ok(()), &mut |_| {})?;
    let img = std::fs::read(output).unwrap();
    assert_eq!(hashes.sha1, sha1(&img));
    Ok(img)
}

/// `img`'s RomFS files, by path, with their bytes.
fn files(img: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let card = read_card(&mut sources(&[img], None), 0, img.len() as u64).unwrap();
    card.tree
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

/// Whether `img`'s RomFS hashes all check: its NCCH's hash of the IVFC
/// header and master hash, and each level's of the one below.
fn hashes_check(img: &[u8]) -> bool {
    let ncch = &img[0x4000..0x4200];
    let romfs = 0x4000 + le32(ncch, 0x1B0) as usize * 0x200;
    let region = le32(ncch, 0x1B8) as usize * 0x200;
    let ivfc = &img[romfs..romfs + 0x60];
    let master = le32(ivfc, 8) as usize;
    let len = |k: usize| le64(ivfc, 0x14 + 0x18 * k) as usize;
    // each level on 4 KiB from the RomFS's start
    let l3 = (0x60 + master).next_multiple_of(0x1000);
    let l1 = (l3 + len(2)).next_multiple_of(0x1000);
    let l2 = (l1 + len(0)).next_multiple_of(0x1000);
    let (l3, l1, l2) = (romfs + l3, romfs + l1, romfs + l2);
    Sha256::digest(&img[romfs..romfs + region])[..] == ncch[0x1E0..0x200]
        && hashes(&img[l1..l1 + len(0)]) == img[romfs + 0x60..romfs + 0x60 + master]
        && hashes(&img[l2..l2 + len(1)]) == img[l1..l1 + len(0)]
        && hashes(&img[l3..l3 + len(2)]) == img[l2..l2 + len(1)]
}

fn exefs() -> Vec<(&'static str, Vec<u8>)> {
    vec![(".code", vec![0xC0; 0x300])]
}

#[test]
fn a_take_builds_a_card_whose_hashes_check() {
    let eu = card(
        &exefs(),
        &[("a.bin", vec![1; 5000]), ("voice.bin", vec![2; 300])],
    )
    .img;
    let jp = card(&exefs(), &[("voice.bin", vec![3; 9000])]).img;
    let img = build(
        &[&eu, &jp],
        "[[ops]]\ntake = \"romfs/voice.bin\"\nfrom = 1",
        None,
    )
    .unwrap();
    assert_eq!(
        files(&img),
        BTreeMap::from([
            ("romfs/a.bin".to_string(), vec![1; 5000]),
            ("romfs/voice.bin".to_string(), vec![3; 9000]),
        ])
    );
    assert!(hashes_check(&img));
    // all before the RomFS is the base's, but for the NCCH's sizes and hash
    let romfs = 0x4000 + le32(&eu[0x4000..], 0x1B0) as usize * 0x200;
    assert_eq!(img[0x4200..romfs], eu[0x4200..romfs]);
    assert_eq!(img.len(), eu.len());
}

#[test]
fn compiling_without_ops_gives_a_built_card_again() {
    let eu = card(&exefs(), &[("a.bin", vec![1; 5000])]).img;
    let built = build(&[&eu], "", None).unwrap();
    assert!(hashes_check(&built));
    assert_eq!(build(&[&built], "", None).unwrap(), built);
}

#[test]
fn files_are_added_in_folders_from_the_payload() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("en")).unwrap();
    std::fs::write(dir.path().join("en/script.txt"), b"hello").unwrap();
    std::fs::write(dir.path().join("empty"), b"").unwrap();
    let eu = card(&exefs(), &[("a.bin", vec![1; 100])]).img;
    let ops = "[[ops]]\nadd = \"romfs/text/en/script.txt\"\nfile = \"en/script.txt\"\n\
               [[ops]]\nadd = \"romfs/text/empty\"\nfile = \"empty\"\n\
               [[ops]]\nadd = \"romfs/z/deep/er/x\"\nfile = \"en/script.txt\"\n\
               [[ops]]\nreplace = \"romfs/a.bin\"\nfile = \"en/script.txt\"";
    let img = build(&[&eu], ops, Some(dir.path())).unwrap();
    assert!(hashes_check(&img));
    let card = read_card(&mut sources(&[&img], None), 0, img.len() as u64).unwrap();
    assert_eq!(
        card.tree.dirs.iter().collect::<Vec<_>>(),
        [
            "romfs",
            "romfs/text",
            "romfs/text/en",
            "romfs/z",
            "romfs/z/deep",
            "romfs/z/deep/er"
        ]
    );
    assert_eq!(
        files(&img),
        BTreeMap::from([
            ("romfs/a.bin".to_string(), b"hello".to_vec()),
            ("romfs/text/empty".to_string(), vec![]),
            ("romfs/text/en/script.txt".to_string(), b"hello".to_vec()),
            ("romfs/z/deep/er/x".to_string(), b"hello".to_vec()),
        ])
    );
}

/// `img` with a second partition of `len` bytes of `byte` after the game's,
/// and the card's filled size saying so.
fn with_manual(mut img: Vec<u8>, len: usize, byte: u8) -> Vec<u8> {
    let end = 0x4000 + le32(&img, 0x124) as usize * 0x200;
    img[end..end + len].fill(byte);
    img[0x128..0x12C].copy_from_slice(&(end as u32 / 0x200).to_le_bytes());
    img[0x12C..0x130].copy_from_slice(&(len as u32 / 0x200).to_le_bytes());
    img[0x300..0x304].copy_from_slice(&((end + len) as u32).to_le_bytes());
    img
}

#[test]
fn the_partitions_after_the_game_s_move_with_its_end() {
    let eu = with_manual(card(&exefs(), &[("a.bin", vec![1; 100])]).img, 0x400, 0x77);
    let jp = card(&exefs(), &[("a.bin", vec![3; 50000])]).img;
    let img = build(&[&eu, &jp], "[[ops]]\ntake = \"romfs/\"\nfrom = 1", None).unwrap();
    let end = 0x4000 + le32(&img, 0x124) as usize * 0x200;
    assert!(end > 0x4000 + le32(&eu, 0x124) as usize * 0x200);
    assert_eq!(le32(&img, 0x128) as usize * 0x200, end);
    assert_eq!(img[end..end + 0x400], [0x77; 0x400]);
    assert_eq!(le32(&img, 0x300) as usize, end + 0x400);
    assert!(img[end + 0x400..].iter().all(|&b| b == 0xFF));
    assert_eq!(img.len(), eu.len());
}

#[test]
fn what_v1_can_t_build_is_refused() {
    let eu = card(&exefs(), &[("a.bin", vec![1; 100])]).img;
    // an ExeFS file
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("code"), b"x").unwrap();
    let ops = "[[ops]]\nadd = \"exefs/.code\"\nfile = \"code\"";
    assert!(matches!(
        build(&[&eu], ops, Some(dir.path())),
        Err(Error::Unsupported(_))
    ));
    // a card that no longer fits
    let big = card(&exefs(), &[("a.bin", vec![1; 2 << 20])]).img;
    let ops = "[[ops]]\ntake = \"romfs/a.bin\"\nfrom = 1";
    assert!(matches!(
        build(&[&eu, &big], ops, None),
        Err(Error::Unsupported(_))
    ));
    // a file in the RomFS's place
    let ops = "[[ops]]\ndelete = \"romfs/\"\n[[ops]]\nadd = \"romfs\"\nfile = \"code\"";
    assert!(matches!(
        build(&[&eu], ops, Some(dir.path())),
        Err(Error::Unsupported(_))
    ));
    // a folder table without its root
    let mut short = eu.clone();
    let l3 = l3_at(&eu);
    short[l3 + 0x10..l3 + 0x14].copy_from_slice(&0u32.to_le_bytes());
    assert!(matches!(build(&[&short], "", None), Err(Error::Corrupt(_))));
    // an encrypted partition
    let mut encrypted = eu.clone();
    encrypted[0x418F] = 0;
    assert!(matches!(
        build(&[&encrypted], "", None),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn a_layout_reads_its_files_from_the_inputs() {
    let eu = card(&exefs(), &[("a.bin", vec![1; 5000])]).img;
    let jp = card(&exefs(), &[("a.bin", vec![9; 7000])]).img;
    let recipe = recipe(
        &[&eu, &jp],
        "[[ops]]\ntake = \"romfs/a.bin\"\nfrom = 1",
        None,
    );
    let lens = [eu.len() as u64, jp.len() as u64];
    let layout: Layout =
        crate::layout(&recipe, &mut sources(&[&eu, &jp], None), &lens, &mut |_| {}).unwrap();
    let jp_file = card_offset(&jp);
    // the file is input 1's bytes, not new ones
    assert!(layout.extents.contains(&crate::Extent::Input {
        input: 1,
        offset: jp_file,
        len: 7000
    }));
}

fn card_offset(img: &[u8]) -> u64 {
    match read_card(&mut sources(&[img], None), 0, img.len() as u64)
        .unwrap()
        .tree
        .files["romfs/a.bin"]
    {
        Data::Input { offset, .. } => offset,
        _ => unreachable!(),
    }
}

/// Where `img`'s RomFS level 3 starts.
fn l3_at(img: &[u8]) -> usize {
    let romfs = 0x4000 + le32(&img[0x4000..], 0x1B0) as usize * 0x200;
    let master = le32(&img[romfs..], 8) as usize;
    romfs + (0x60 + master).next_multiple_of(0x1000)
}
