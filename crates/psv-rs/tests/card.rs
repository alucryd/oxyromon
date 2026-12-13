//! Reading, extracting and rewriting the synthetic card, in each of the shapes
//! its dumpers write it.

use std::path::{Path, PathBuf};

use psv_rs::{Error, Image, Kind, Stripped};
use test_support::vita;

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Every file under `dir`, by its `/`-separated path, and its bytes.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = vec![];
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(at) = dirs.pop() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let name = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

fn sorted(mut files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    files.sort();
    files
}

#[test]
fn each_dump_is_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    for (name, bytes, kind, offset, footer) in [
        ("img.img", card.img.clone(), Kind::Img, 0, 0),
        (
            "blackfin.psv",
            vita::blackfin(&card.img),
            Kind::BlackFin,
            0,
            vita::FOOTER,
        ),
        ("psv.psv", vita::psv(&card.img, b"PSV\0"), Kind::Psv, 512, 0),
        ("vci.vci", vita::psv(&card.img, b"VCI\0"), Kind::Vci, 512, 0),
    ] {
        let image = Image::open(&write(dir.path(), name, &bytes)).unwrap();
        assert_eq!(image.kind, kind, "{name}");
        assert_eq!(image.offset, offset, "{name}");
        assert_eq!(image.card.size, vita::IMAGE as u64, "{name}");
        assert_eq!(image.footer(), footer as u64, "{name}");
        assert_eq!(image.header.is_some(), offset > 0, "{name}");
    }
}

#[test]
fn what_is_not_a_card_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let not = write(dir.path(), "not.img", &[0u8; 4096]);
    assert!(matches!(Image::open(&not), Err(Error::BadMagic { .. })));
    let short = write(dir.path(), "short.img", &card.img[..card.img.len() / 2]);
    assert!(matches!(Image::open(&short), Err(Error::Corrupt(_))));
}

#[test]
fn the_files_are_listed_with_their_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let input = write(dir.path(), "card.psv", &vita::psv(&card.img, b"PSV\0"));
    let files = psv_rs::files(&input).unwrap();
    let mut listed: Vec<(String, u64)> = files
        .iter()
        .map(|file| (file.path.clone(), file.size))
        .collect();
    listed.sort();
    let mut expected: Vec<(String, u64)> = card
        .files
        .iter()
        .map(|(path, bytes)| (path.clone(), bytes.len() as u64))
        .collect();
    expected.sort();
    assert_eq!(listed, expected);
    // the fragmented file takes three extents, the contiguous one one
    let extents = |name: &str| {
        files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap()
            .extents
            .len()
    };
    assert_eq!(extents("data.bin"), 3);
    assert_eq!(extents("eboot.bin"), 1);
    assert_eq!(extents("empty.txt"), 0);
}

#[test]
fn each_dump_extracts_to_the_same_files() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    for (name, bytes) in [
        ("img.img", card.img.clone()),
        ("blackfin.psv", vita::blackfin(&card.img)),
        ("psv.psv", vita::psv(&card.img, b"PSV\0")),
    ] {
        let input = write(dir.path(), name, &bytes);
        let output = dir.path().join(format!("{name}.files"));
        let mut read = 0;
        psv_rs::extract(&input, &output, &mut |n| read += n).unwrap();
        // past its valid data, save.dat reads as zeros
        assert_eq!(tree(&output), sorted(card.files.clone()), "{name}");
        assert_eq!(read, bytes.len() as u64, "{name}");
        assert!(!dir.path().join(format!("{name}.files.part")).exists());
    }
}

#[test]
fn an_extraction_never_writes_over_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let input = write(dir.path(), "card.img", &card.img);
    let output = dir.path().join("card");
    std::fs::create_dir(&output).unwrap();
    assert!(psv_rs::extract(&input, &output, &mut |_| {}).is_err());
}

#[test]
fn an_extraction_never_clears_the_folder_its_dump_is_in() {
    let dir = tempfile::tempdir().unwrap();
    let staging = dir.path().join("card.part");
    std::fs::create_dir(&staging).unwrap();
    let card = vita::card();
    let input = write(&staging, "card.img", &card.img);
    let output = dir.path().join("card");
    assert!(psv_rs::extract(&input, &output, &mut |_| {}).is_err());
    assert_eq!(std::fs::read(&input).unwrap(), card.img);
}

#[test]
fn a_stale_staging_folder_is_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let input = write(dir.path(), "card.img", &card.img);
    let output = dir.path().join("card");
    let staging = dir.path().join("card.part");
    std::fs::create_dir(&staging).unwrap();
    write(&staging, "stale", b"x");
    psv_rs::extract(&input, &output, &mut |_| {}).unwrap();
    assert!(!output.join("stale").exists());
}

#[test]
fn a_broken_chain_fails_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    // the FAT lies 24 sectors into the partition, at 0x8000
    let fat = 0x8000 + 24 * 512;
    for (cluster, next) in [
        // data.bin's chain ends at its second cluster of three
        (11, 0xFFFF_FFFFu32),
        // the root, the one chain without a length, back to itself
        (2, 2),
    ] {
        let mut img = vita::card().img;
        img[fat + cluster * 4..fat + cluster * 4 + 4].copy_from_slice(&next.to_le_bytes());
        let input = write(dir.path(), "card.img", &img);
        let output = dir.path().join("card");
        let error = psv_rs::extract(&input, &output, &mut |_| {}).unwrap_err();
        assert!(matches!(error, Error::Corrupt(_)), "{error}");
        assert!(!output.exists());
        assert!(!dir.path().join("card.part").exists());
    }
}

#[test]
fn a_size_past_the_partition_fails_before_writing_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut img = vita::card().img;
    // save.dat's stream entry, the 14th entry of the title's directory, in
    // cluster 5: its data length, which its zeros past its 2000 valid bytes
    // would be written out to
    let stream = 0x8000 + 64 * 512 + 3 * 32768 + 13 * 32;
    img[stream + 0x18..stream + 0x20].copy_from_slice(&(1u64 << 62).to_le_bytes());
    let input = write(dir.path(), "card.img", &img);
    let output = dir.path().join("card");
    let error = psv_rs::extract(&input, &output, &mut |_| {}).unwrap_err();
    assert!(error.to_string().contains("past its partition"), "{error}");
    assert!(!output.exists());
    assert!(!dir.path().join("card.part").exists());
}

#[test]
fn a_crafted_file_system_fails_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    // the partition, at 0x8000; the title's directory, cluster 5, its first
    // entry set eboot.bin's: its stream entry, then its name's
    let partition = 0x8000;
    let title = partition + 64 * 512 + 3 * 32768;
    let name = |img: &mut Vec<u8>, units: &[u16]| {
        img[title + 32 + 3] = units.len() as u8;
        for (i, unit) in units.iter().enumerate() {
            img[title + 66 + 2 * i..title + 68 + 2 * i].copy_from_slice(&unit.to_le_bytes());
        }
    };
    for (why, case) in [
        // a name that climbs out of its directory
        ("unsafe exFAT name", 0),
        // a name holding a separator
        ("unsafe exFAT name", 1),
        // a name that is not UTF-16
        ("not UTF-16", 2),
        // a cluster heap past the partition
        ("past its partition", 3),
    ] {
        let mut img = vita::card().img;
        match case {
            0 => name(&mut img, &[b'.' as u16, b'.' as u16]),
            1 => name(&mut img, &[b'a' as u16, b'/' as u16, b'b' as u16]),
            2 => name(&mut img, &[0xD800]),
            _ => img[partition + 0x5C..partition + 0x60]
                .copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes()),
        }
        let input = write(dir.path(), "card.img", &img);
        let output = dir.path().join("card");
        let error = psv_rs::extract(&input, &output, &mut |_| {}).unwrap_err();
        assert!(matches!(error, Error::Corrupt(_)), "{error}");
        assert!(error.to_string().contains(why), "{why}: {error}");
        assert!(!output.exists());
        assert!(!dir.path().join("card.part").exists());
    }
}

#[test]
fn a_header_comes_off_and_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    for magic in [b"PSV\0", b"VCI\0"] {
        let mut dump = vita::psv(&card.img, magic);
        dump.extend_from_slice(&[0xAB; 1024]);
        let input = write(dir.path(), "card.psv", &dump);
        let img = dir.path().join("card.img");
        let mut read = 0;
        let stripped = psv_rs::to_img(&input, &img, &mut |n| read += n).unwrap();
        assert_eq!(read, dump.len() as u64);
        assert_eq!(std::fs::read(&img).unwrap(), card.img);
        assert_eq!(&stripped.header[..], &dump[..512]);
        assert_eq!(stripped.footer, vec![0xAB; 1024]);
        assert_eq!(Image::open(&img).unwrap().kind, Kind::Img);

        let back = dir.path().join("back.psv");
        psv_rs::from_img(&img, &stripped, &back, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read(&back).unwrap(), dump);
    }
}

#[test]
fn only_a_psv_or_vci_header_comes_off() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let blackfin = write(dir.path(), "card.psv", &vita::blackfin(&card.img));
    let img = dir.path().join("card.img");
    assert!(matches!(
        psv_rs::to_img(&blackfin, &img, &mut |_| {}),
        Err(Error::Unsupported(_))
    ));
    assert!(!img.exists());

    let alone = write(dir.path(), "alone.img", &card.img);
    let wrong = Stripped {
        header: [0; 512],
        footer: vec![],
    };
    let output = dir.path().join("out.psv");
    assert!(matches!(
        psv_rs::from_img(&alone, &wrong, &output, &mut |_| {}),
        Err(Error::BadMagic { .. })
    ));
    // nor onto what is more than an image
    let header = Stripped {
        header: vita::psv(&card.img, b"PSV\0")[..512].try_into().unwrap(),
        footer: vec![],
    };
    assert!(matches!(
        psv_rs::from_img(&blackfin, &header, &output, &mut |_| {}),
        Err(Error::Unsupported(_))
    ));
    assert!(!output.exists());
}

#[test]
fn a_vci_dump_becomes_the_psv_dump_of_its_card() {
    use sha1::Sha1;
    use sha2::{Digest, Sha256};

    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    // past its image, as a dumper writes the card's whole size
    let vci = vita::vci(&card.img, 4096);
    let data = &vci[512..];
    let input = write(dir.path(), "card.vci", &vci);
    let output = dir.path().join("card.psv");
    let mut read = 0;
    psv_rs::vci_to_psv(&input, &output, &mut |n| read += n).unwrap();
    assert_eq!(read, vci.len() as u64);

    let psv = std::fs::read(&output).unwrap();
    assert_eq!(Image::open(&output).unwrap().kind, Kind::Psv);
    assert_eq!(
        &psv[512..],
        data,
        "the data is copied as it is, tail included"
    );
    // the header, as PSVgameSD writes it, from the keys of the VCI's
    let keys = &vci[0x10..0x50];
    let mut header = vec![0u8; 512];
    header[..4].copy_from_slice(b"PSV\0");
    header[4] = 1;
    header[0x0c..0x2c].copy_from_slice(&Sha256::digest(keys));
    header[0x2c..0x40].copy_from_slice(&Sha1::digest(&keys[..32]));
    header[0x40..0x60].copy_from_slice(&Sha256::digest(data));
    header[0x60..0x68].copy_from_slice(&(data.len() as u64).to_le_bytes());
    header[0x68] = 1;
    assert_eq!(&psv[..512], &header[..]);
}

#[test]
fn only_a_whole_vci_dump_becomes_a_psv_one() {
    let dir = tempfile::tempdir().unwrap();
    let card = vita::card();
    let output = dir.path().join("out.psv");
    let psv = write(dir.path(), "card.psv", &vita::psv(&card.img, b"PSV\0"));
    assert!(matches!(
        psv_rs::vci_to_psv(&psv, &output, &mut |_| {}),
        Err(Error::Unsupported(_))
    ));
    // a VCI header giving another size than what follows it
    let mut vci = vita::vci(&card.img, 0);
    vci.extend([0u8; 512]);
    let longer = write(dir.path(), "longer.vci", &vci);
    assert!(matches!(
        psv_rs::vci_to_psv(&longer, &output, &mut |_| {}),
        Err(Error::Corrupt(_))
    ));
    assert!(!output.exists());
}

/// A card's license: counting bytes, its flags with 0x400 set, SKU 1.
fn rif() -> Vec<u8> {
    let mut rif: Vec<u8> = (0..0x200).map(|i| i as u8).collect();
    rif[6..8].copy_from_slice(&0x0C01u16.to_be_bytes());
    rif[0xFC..0x100].copy_from_slice(&1u32.to_be_bytes());
    rif
}

#[test]
fn a_card_exports_to_nonpdrm_from_either_header() {
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    let game = [
        ("eboot.bin", vec![0x45; 5000]),
        ("sce_sys/param.sfo", vita::param_sfo(Some("Test Game"))),
    ];
    let mut files: Vec<(String, Vec<u8>)> = game
        .iter()
        .map(|(path, bytes)| (format!("app/PCSE00001/{path}"), bytes.clone()))
        .collect();
    files.push(("license/app/PCSE00001/0123.rif".into(), rif()));
    files.push(("gc/param.sfo".into(), vita::param_sfo(None)));
    let card = vita::game_card(&files);
    // the card's 64 keys, as a VCI header holds them, and a PSV header
    // their SHA-256
    let keys = [0x0A; 64];
    let mut vci = vec![0; 512];
    vci[..4].copy_from_slice(b"VCI\0");
    vci[0x10..0x50].copy_from_slice(&keys);
    let mut psv = vec![0; 512];
    psv[..4].copy_from_slice(b"PSV\0");
    psv[0x0C..0x2C].copy_from_slice(&sha2::Sha256::digest(keys));
    for (name, header) in [("vci.vci", vci), ("psv.psv", psv)] {
        let input = write(dir.path(), name, &[header, card.img.clone()].concat());
        let output = dir.path().join(format!("{name}.app"));
        let mut read = 0;
        let title_id = psv_rs::to_nonpdrm(&input, &output, &[1; 16], &mut |n| read += n).unwrap();
        assert_eq!(title_id, "PCSE00001");
        assert_eq!(read, card.img.len() as u64 + 512, "{name}");
        let tree = tree(&output);
        let (work, app): (Vec<_>, Vec<_>) = tree
            .into_iter()
            .partition(|(path, _)| path == "sce_sys/package/work.bin");
        let expected: Vec<_> = game
            .iter()
            .map(|(p, b)| (p.to_string(), b.clone()))
            .collect();
        assert_eq!(app, sorted(expected), "{name}");
        // known answer, from Vita3K's derivation written apart from this one
        assert_eq!(
            sha1::Sha1::digest(&work[0].1)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            "2c914279be9b1f8429a844ae7812f5d5de824fd3",
            "{name}"
        );
        assert_eq!(
            work[0].1[0x50..0x60],
            *b"\x18\xed\x4a\x46\xcd\x04\x78\x97\xf6\xc5\x2d\x2a\xb1\x0a\x5f\x93"
        );
    }
    // an image alone holds no card keys
    let input = write(dir.path(), "img.img", &card.img);
    let output = dir.path().join("img.app");
    assert!(matches!(
        psv_rs::to_nonpdrm(&input, &output, &[1; 16], &mut |_| {}),
        Err(Error::Unsupported(_))
    ));
    assert!(!output.exists());
}
