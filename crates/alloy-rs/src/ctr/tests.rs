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

/// `img`'s ExeFS and RomFS files, by path, with their bytes.
fn files(img: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let card = read_card(&mut sources(&[img], None), 0, img.len() as u64).unwrap();
    card.tree
        .files
        .into_iter()
        .map(|(path, data)| match data {
            Data::Input { offset, len, .. } => {
                (path, img[offset as usize..(offset + len) as usize].to_vec())
            }
            Data::Payload { .. } | Data::Patched(_) => unreachable!(),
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
            ("exefs/.code".to_string(), vec![0xC0; 0x300]),
            ("romfs/a.bin".to_string(), vec![1; 5000]),
            ("romfs/voice.bin".to_string(), vec![3; 9000]),
        ])
    );
    assert!(hashes_check(&img));
    // all before the RomFS is the base's, but for the NCCH's sizes and hash
    let romfs = 0x4000 + le32(&eu[0x4000..], 0x1B0) as usize * 0x200;
    assert_eq!(img[0x41A0..0x41B0], eu[0x41A0..0x41B0]);
    assert_eq!(img[0x41C0..0x41E0], eu[0x41C0..0x41E0]);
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
            "exefs",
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
            ("exefs/.code".to_string(), vec![0xC0; 0x300]),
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
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("code"), b"x").unwrap();
    for path in ["exefs/too-long!", "exefs/sub/name", "exefs/é", "other/file"] {
        let ops = format!(
            r#"[[ops]]
add = "{path}"
file = "code""#
        );
        assert!(matches!(
            build(&[&eu], &ops, Some(dir.path())),
            Err(Error::Unsupported(_))
        ));
    }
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

#[test]
fn a_damaged_romfs_is_refused() {
    let files = tempfile::tempdir().unwrap();
    std::fs::write(files.path().join("new"), [1; 50]).unwrap();
    let ops = r#"
        [[ops]]
        delete = "romfs/text"
        [[ops]]
        add = "romfs/dir/a.bin"
        file = "new"
        [[ops]]
        add = "romfs/dir/b.bin"
        file = "new"
    "#;
    let base = card(&exefs(), &[("text", vec![3; 7])]).img;
    let img = build(&[&base], ops, Some(files.path())).unwrap();
    let romfs = 0x4000 + le32(&img[0x4000..], 0x1B0) as usize * 0x200;
    let l3 = l3_at(&img);
    // the entries of `dir`, past the root's, and of its two files
    let dir = l3 + le32(&img[l3..], 0xC) as usize + 0x18;
    let a = l3 + le32(&img[l3..], 0x1C) as usize;
    let b = a + 0x20 + 12;
    for (at, bytes, message) in [
        (romfs, &b"NOPE"[..], "no IVFC header"),
        (romfs + 0x1C, &[13], "IVFC blocks other than 4 KiB"),
        (romfs + 0x44 + 4, &[1], "level 3 past the RomFS"),
        (l3, &[0], "RomFS metadata"),
        (dir + 0x14, &[0xFF, 0xFF], "a RomFS folder's name"),
        (dir, &[0x18], "a RomFS folder's parent"),
        (dir + 0x18, b"/", "RomFS name \"/ir\""),
        (a + 0x1C, &[0xFF, 0xFF], "a RomFS file's name"),
        (a, &[1], "a RomFS file's folder"),
        (a + 0x10 + 4, &[1], "\"romfs/dir/a.bin\" past level 3"),
        (b + 0x20, b"a", "\"romfs/dir/a.bin\" twice"),
    ] {
        let mut img = img.clone();
        img[at..at + bytes.len()].copy_from_slice(bytes);
        let error = read_card(&mut sources(&[&img], None), 0, img.len() as u64)
            .err()
            .unwrap_or_else(|| panic!("{message}: accepted"))
            .to_string();
        assert!(error.contains(message), "{message}: {error}");
    }
}

#[test]
fn a_card_with_damaged_headers_is_refused() {
    let img = card(&exefs(), &[("text", vec![3; 7])]).img;
    let ncch = 0x4000;
    for (at, bytes, message) in [
        (0x100, &b"NOPE"[..], "NCSD"),
        (0x124, &[0; 4], "no game partition"),
        // a second partition where the game's starts
        (
            0x128,
            &[0x20, 0, 0, 0, 1, 0, 0, 0],
            "a partition before the game's",
        ),
        (ncch + 0x100, b"NOPE", "NCCH"),
        (ncch + 0x1B4, &[0; 4], "whose RomFS is not last"),
        // the partition one unit long, its RomFS then past it
        (0x124, &[1, 0, 0, 0], "RomFS outside the game partition"),
    ] {
        let mut img = img.clone();
        img[at..at + bytes.len()].copy_from_slice(bytes);
        let error = read_card(&mut sources(&[&img], None), 0, img.len() as u64)
            .err()
            .unwrap_or_else(|| panic!("{message}: accepted"))
            .to_string();
        assert!(error.contains(message), "{message}: {error}");
    }
}

#[test]
fn exefs_edits_rehash_the_files_and_move_the_romfs_and_manual() {
    let dir = tempfile::tempdir().unwrap();
    let code = vec![0x55; 0x1234];
    std::fs::write(dir.path().join("code.bin"), &code).unwrap();
    std::fs::write(dir.path().join("new"), b"new").unwrap();
    let base = card(
        &[(".code", vec![1; 100]), ("icon", vec![2; 300])],
        &[("text", vec![3; 7])],
    )
    .img;
    let mut base = with_manual(base, 0x400, 0x77);
    base.copy_within(0x4100..0x4200, 0x1100);
    let other = card(&[("banner", vec![4; 513])], &[("text", vec![5; 8])]).img;
    let ops = r#"
        [[ops]]
        replace = "exefs/.code"
        file = "code.bin"
        [[ops]]
        delete = "exefs/icon"
        [[ops]]
        take = "exefs/banner"
        from = 1
        [[ops]]
        add = "exefs/eight888"
        file = "new"
        [[ops]]
        take = "romfs/text"
        from = 1
    "#;
    let img = build(&[&base, &other], ops, Some(dir.path())).unwrap();
    let ncch = &img[0x4000..0x4200];
    assert_eq!(img[0x1100..0x1200], ncch[0x100..]);
    assert_eq!(le32(ncch, 0x1A0), 1);
    // Header, ten sectors of code, two of banner and one of new data.
    assert_eq!(le32(ncch, 0x1A4), 14);
    assert_eq!(le32(ncch, 0x1A8), 1);
    assert_eq!(le32(ncch, 0x1B0), 15);
    let header = &img[0x4200..0x4400];
    assert_eq!(Sha256::digest(header)[..], ncch[0x1C0..0x1E0]);
    let expected = [
        (".code", code),
        ("banner", vec![4; 513]),
        ("eight888", b"new".to_vec()),
    ];
    let actual = files(&img);
    assert_eq!(actual.len(), 4);
    assert_eq!(actual["romfs/text"], [5; 8]);
    for (i, (name, bytes)) in expected.iter().enumerate() {
        assert_eq!(&actual[&format!("exefs/{name}")], bytes);
        let at = i * 16;
        assert_eq!(&header[at..at + name.len()], name.as_bytes());
        assert_eq!(le32(header, at + 8), [0, 0x1400, 0x1800][i]);
        assert_eq!(le32(header, at + 12), bytes.len() as u64);
        let end = 0x200 - i * 32;
        assert_eq!(Sha256::digest(bytes)[..], header[end - 32..end]);
    }
    assert!(hashes_check(&img));
    let end = 0x4000 + le32(ncch, 0x104) as usize * 0x200;
    assert_eq!(le32(ncch, 0x104), le32(&img, 0x124));
    assert_eq!(le32(&img, 0x128) as usize * 0x200, end);
    assert_eq!(img[end..end + 0x400], [0x77; 0x400]);
    assert!(build(&[&img], "", None).unwrap() == img);
}

#[test]
fn exefs_keeps_the_compression_flag_and_the_romfs_alignment() {
    // Make space for an exheader, then pad the RomFS start to 4 KiB.
    let mut base = card(&[(".code", vec![1; 100])], &[("a", vec![7; 10])]).img;
    let old_len = le32(&base, 0x124) as usize;
    let end = 0x4000 + old_len * 0x200;
    base.copy_within(0x4600..end, 0x5000);
    base.copy_within(0x4200..0x4600, 0x4A00);
    base[0x4200..0x4A00].fill(0);
    base[0x420D] = 1;
    base[0x4E00..0x5000].fill(0);
    for (at, value) in [
        (0x124, old_len + 5),
        (0x4104, old_len + 5),
        (0x4180, 0x400),
        (0x41A0, 5),
        (0x41B0, 8),
    ] {
        base[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }
    let code = vec![0xAA; 1200];
    let other = card(&[(".code", code.clone())], &[("a", vec![2; 10])]).img;
    let img = build(
        &[&base, &other],
        "[[ops]]\ntake = \"exefs/\"\nfrom = 1",
        None,
    )
    .unwrap();
    assert_eq!(img[0x4200..0x4A00], base[0x4200..0x4A00]);
    assert_eq!(files(&img)["exefs/.code"], code);
    assert_eq!(le32(&img, 0x41B0), 16);
    assert!(img[0x5200..0x6000].iter().all(|&b| b == 0));
    assert!(hashes_check(&img));
    let shrunk = build(
        &[&img, &base],
        "[[ops]]\ntake = \"exefs/.code\"\nfrom = 1",
        None,
    )
    .unwrap();
    assert_eq!(le32(&shrunk, 0x41B0), 8);
    assert!(hashes_check(&shrunk));
}

#[test]
fn invalid_exefs_entries_and_an_eleventh_file_are_refused() {
    let base = card(
        &[(".code", vec![1; 16]), ("icon", vec![2; 4])],
        &[("a", vec![1; 1])],
    )
    .img;
    for (at, bytes) in [
        (0x4200, &b"../x"[..]),
        (0x4210, b".code"),
        (0x4208, &[0xFF; 4]),
        (0x41A4, &[0xFF; 4]),
    ] {
        let mut bad = base.clone();
        bad[at..at + bytes.len()].copy_from_slice(bytes);
        assert!(matches!(build(&[&bad], "", None), Err(Error::Corrupt(_))));
    }
    let ops = (0..9)
        .map(|i| format!("[[ops]]\ntake = \"romfs/a\"\nfrom = 0\nto = \"exefs/{i}\"\n"))
        .collect::<String>();
    assert!(matches!(
        build(&[&base], &ops, None),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn an_exefs_can_be_added_to_a_card_that_has_none() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("code"), b"code!").unwrap();
    let base = card(&[], &[("a.bin", vec![1; 100])]).img;
    let ops = "[[ops]]\nadd = \"exefs/.code\"\nfile = \"code\"";
    let img = build(&[&base], ops, Some(dir.path())).unwrap();
    let ncch = &img[0x4000..0x4200];
    assert_eq!(le32(ncch, 0x1A0), 1);
    // The header, then one sector of code, and the RomFS after both.
    assert_eq!(le32(ncch, 0x1A4), 2);
    assert_eq!(le32(ncch, 0x1B0), 3);
    let header = &img[0x4200..0x4400];
    assert_eq!(&header[..5], b".code");
    assert_eq!(le32(header, 8), 0);
    assert_eq!(le32(header, 12), 5);
    assert_eq!(Sha256::digest(b"code!")[..], header[0x1E0..0x200]);
    assert_eq!(
        files(&img),
        BTreeMap::from([
            ("exefs/.code".to_string(), b"code!".to_vec()),
            ("romfs/a.bin".to_string(), vec![1; 100]),
        ])
    );
    assert!(hashes_check(&img));
    assert!(build(&[&img], "", None).unwrap() == img);
}

#[test]
fn deleting_every_exefs_file_leaves_an_empty_one() {
    let base = card(&exefs(), &[("a.bin", vec![1; 100])]).img;
    let img = build(&[&base], "[[ops]]\ndelete = \"exefs/.code\"", None).unwrap();
    let ncch = &img[0x4000..0x4200];
    assert_eq!(le32(ncch, 0x1A0), 1);
    assert_eq!(le32(ncch, 0x1A4), 1);
    // The base's RomFS was not on 4 KiB, so the new one follows the
    // empty header immediately, where the files used to end.
    assert_eq!(le32(ncch, 0x1B0), 2);
    assert!(img[0x4200..0x4400].iter().all(|&b| b == 0));
    assert_eq!(
        files(&img),
        BTreeMap::from([("romfs/a.bin".to_string(), vec![1; 100])])
    );
    assert!(hashes_check(&img));
    assert!(build(&[&img], "", None).unwrap() == img);
}
