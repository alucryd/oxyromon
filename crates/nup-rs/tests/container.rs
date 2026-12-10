//! Reading, verifying and extracting synthetic containers, and refusing
//! malformed ones.

use std::path::{Path, PathBuf};

use nup_rs::{Error, Kind, Nup};
use test_support::nup::{self, ADDON, BASE, PACKAGES, Package, STANDALONE_UPDATE, TOC, UPDATE};

fn write(dir: &Path, bytes: &[u8]) -> PathBuf {
    let path = dir.join("game.nup");
    std::fs::write(&path, bytes).unwrap();
    path
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// Where the directory records, the file records and the children array start.
fn records(bytes: &[u8]) -> (usize, usize, usize) {
    let packages = u32::from_le_bytes(bytes[TOC + 4..TOC + 8].try_into().unwrap()) as usize;
    let dirs = PACKAGES + packages * 0x40;
    let files = dirs + u64_at(bytes, TOC + 8) as usize * 0x18;
    let slots = files + u64_at(bytes, TOC + 0x10) as usize * 0x50;
    (dirs, files, slots)
}

fn open(bytes: &[u8]) -> nup_rs::Result<Nup> {
    let dir = tempfile::tempdir().unwrap();
    Nup::open(&write(dir.path(), bytes))
}

#[test]
fn packages_and_their_metadata_are_read() {
    for zstd in [false, true] {
        let nup = open(&nup::game(zstd)).unwrap();
        let packages = nup.packages();
        assert_eq!(packages.len(), 3);

        let base = &packages[0];
        assert_eq!(
            (base.kind, base.title_id, base.version),
            (Kind::Base, 0x0400_A3A0_1EE4_C000, 0)
        );
        assert!(!base.standalone_update);
        assert_eq!(base.meta.name.as_deref(), Some("Synthetic Game"));
        assert_eq!(base.meta.display_version.as_deref(), Some("1.0.0"));
        assert_eq!(base.meta.publisher.as_deref(), Some("oxyromon"));
        assert_eq!(base.meta.build_id, Some([0xAB; 32]));
        assert_eq!(
            base.meta.names,
            [
                ("ja".to_string(), "合成ゲーム".to_string()),
                ("en-us".to_string(), "Synthetic Game".to_string())
            ]
        );
        assert_eq!(base.files, 5);

        let update = &packages[1];
        assert_eq!((update.kind, update.version), (Kind::Update, 0x20000));
        assert_eq!(update.meta.display_version.as_deref(), Some("1.2.0"));
        assert_eq!(update.meta.name, None);
        assert_eq!(packages[2].kind, Kind::Addon);
    }
}

#[test]
fn verify_reads_the_whole_container() {
    for zstd in [false, true] {
        let bytes = nup::game(zstd);
        let nup = open(&bytes).unwrap();
        let mut read = 0;
        nup.verify(&mut |n| read += n).unwrap();
        assert_eq!(read, bytes.len() as u64);
    }
}

#[test]
fn identical_files_share_one_extent() {
    let raw = nup::game(false);
    // level.bin, its copy and the update's: one extent of 4,608 bytes, which
    // each package still reads for each of its files
    let nup = open(&raw).unwrap();
    assert!(raw.len() < 2 * 4608);
    assert!(nup.packages()[0].stored_size > 2 * 4608);
}

#[test]
fn a_package_is_extracted_with_its_empty_files_and_folders() {
    for zstd in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let nup = Nup::open(&write(dir.path(), &nup::game(zstd))).unwrap();
        let output = dir.path().join("base");
        let mut read = 0;
        nup.extract(0, &output, &mut |n| read += n).unwrap();
        assert_eq!(read, nup.packages()[0].stored_size);
        assert_eq!(
            std::fs::read(output.join("exefs/main")).unwrap(),
            b"NSO0 main"
        );
        assert_eq!(
            std::fs::read(output.join("romfs/same.bin")).unwrap(),
            b"oxyromon ".repeat(512)
        );
        assert_eq!(
            std::fs::read(output.join("romfs/data/empty.bin")).unwrap(),
            b""
        );
        assert!(output.join("romfs/empty").is_dir());
        assert!(!dir.path().join("base.part").exists());

        let output = dir.path().join("dlc");
        nup.extract(2, &output, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read(output.join("romfs/dlc.bin")).unwrap(), b"dlc");
    }
}

#[test]
fn extracting_again_replaces_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let nup = Nup::open(&write(dir.path(), &nup::game(false))).unwrap();
    let output = dir.path().join("base");
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("stale"), b"stale").unwrap();
    nup.extract(0, &output, &mut |_| {}).unwrap();
    assert!(!output.join("stale").exists());
    assert!(output.join("exefs/main").is_file());
}

#[test]
fn a_corrupt_file_fails_verify_and_extract_without_leaving_anything() {
    let mut bytes = nup::game(false);
    let at = bytes.windows(9).position(|w| w == b"NSO0 main").unwrap();
    bytes[at] = b'X';
    let dir = tempfile::tempdir().unwrap();
    let nup = Nup::open(&write(dir.path(), &bytes)).unwrap();
    assert!(matches!(nup.verify(&mut |_| {}), Err(Error::Corrupt(_))));
    let output = dir.path().join("base");
    assert!(matches!(
        nup.extract(0, &output, &mut |_| {}),
        Err(Error::Corrupt(_))
    ));
    assert!(!output.exists());
    assert!(!dir.path().join("base.part").exists());
}

#[test]
fn a_corrupt_zstd_frame_fails_verify() {
    let bytes = nup::game(true);
    let (_, files, _) = records(&bytes);
    // the first compressed extent
    let mut at = files;
    while bytes[at + 0x40] != 1 {
        at += 0x50;
    }
    let offset = u64_at(&bytes, at + 0x10) as usize;
    let mut bytes = bytes;
    bytes[offset + 8] ^= 0xFF;
    let nup = open(&bytes).unwrap();
    assert!(matches!(nup.verify(&mut |_| {}), Err(Error::Corrupt(_))));
}

#[test]
fn a_name_that_is_a_path_is_refused() {
    let bytes = nup::build(
        &[Package::new(BASE, 1, 0).file("romfs/..", b"x".to_vec())],
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let nup = Nup::open(&write(dir.path(), &bytes)).unwrap();
    let output = dir.path().join("base");
    assert!(matches!(
        nup.extract(0, &output, &mut |_| {}),
        Err(Error::Corrupt(_))
    ));
    assert!(!output.exists());
    assert!(!dir.path().join("base.part").exists());
}

#[test]
fn updates_without_a_base_must_be_flagged_standalone() {
    let mut update = Package::new(UPDATE, 1, 0x10000).file("romfs/a", b"a".to_vec());
    assert!(matches!(
        open(&nup::build(&[update], false)),
        Err(Error::Corrupt(_))
    ));
    update = Package::new(UPDATE, 1, 0x10000).file("romfs/a", b"a".to_vec());
    update.flags = STANDALONE_UPDATE;
    let nup = open(&nup::build(&[update, Package::new(ADDON, 2, 0)], false)).unwrap();
    assert!(nup.packages()[0].standalone_update);
}

#[test]
fn the_reference_packers_shifted_meta_types_are_read_as_meant() {
    // a55uka/nup#35: every type one too low, the dump name always written
    let bytes = nup::build(
        &[Package::new(BASE, 1, 0)
            .meta(0x0000, b"META npdm".to_vec())
            .meta(0x0003, b"2.0.1".to_vec())
            .meta(0x0004, b"Shifted Game".to_vec())
            .meta(0x0006, vec![0xCD; 32])
            .meta(0x0007, b"dump".to_vec())
            .meta(0x0008, nup::localized(&[("fr", b"Jeu")]))],
        false,
    );
    let nup = open(&bytes).unwrap();
    let meta = &nup.packages()[0].meta;
    assert_eq!(meta.name.as_deref(), Some("Shifted Game"));
    assert_eq!(meta.display_version.as_deref(), Some("2.0.1"));
    assert_eq!(meta.build_id, Some([0xCD; 32]));
    assert_eq!(meta.names, [("fr".to_string(), "Jeu".to_string())]);
}

#[test]
fn bad_localized_titles_are_refused() {
    for payload in [
        nup::localized(&[("", b"x")]),
        nup::localized(&[("ja", b"x"), ("JA", b"y")]),
        nup::localized(&[("ja", b"x")])[..5].to_vec(),
    ] {
        let bytes = nup::build(&[Package::new(BASE, 1, 0).meta(0x0009, payload)], false);
        assert!(matches!(open(&bytes), Err(Error::Corrupt(_))));
    }
}

/// `edit` applied to the fixture, its TOC hash written back when `rehash`.
fn refused(edit: impl Fn(&mut Vec<u8>), rehash: bool) -> Error {
    let mut bytes = nup::game(false);
    edit(&mut bytes);
    if rehash {
        nup::rehash(&mut bytes);
    }
    open(&bytes).err().expect("a malformed container opens")
}

#[test]
fn malformed_superblocks_are_refused() {
    assert!(matches!(
        refused(|b| b[0] = b'X', false),
        Error::BadMagic { .. }
    ));
    assert!(matches!(
        refused(|b| b[3] = 2, false),
        Error::Unsupported(_)
    ));
    assert!(matches!(
        refused(|b| b.truncate(0x40), false),
        Error::Corrupt(_)
    ));
    assert!(matches!(refused(|b| b.push(0), false), Error::Corrupt(_)));
    assert!(matches!(
        refused(|b| b[0x4C] = 1, false),
        Error::Unsupported(_)
    ));
    assert!(matches!(refused(|b| b[0x60] = 1, false), Error::Corrupt(_)));
    // the blob region before the end of the TOC
    assert!(matches!(
        refused(
            |b| b[0x38..0x40].copy_from_slice(&0x80u64.to_le_bytes()),
            false
        ),
        Error::Corrupt(_)
    ));
    assert!(matches!(refused(|b| b[0x48] = 0, false), Error::Corrupt(_)));
    assert!(matches!(open(b"NU"), Err(Error::BadMagic { .. })));
}

#[test]
fn a_table_of_contents_not_matching_its_hash_is_refused() {
    assert!(matches!(
        refused(|b| b[TOC + 0x30] ^= 1, false),
        Error::Corrupt(_)
    ));
}

#[test]
fn malformed_records_are_refused() {
    // an unknown package kind, then package flag
    assert!(matches!(
        refused(|b| b[PACKAGES + 0x18] = 5, true),
        Error::Unsupported(_)
    ));
    assert!(matches!(
        refused(|b| b[PACKAGES + 0x19] = 2, true),
        Error::Unsupported(_)
    ));
    // a root out of range
    assert!(matches!(
        refused(|b| b[PACKAGES + 0x08] = 0xFF, true),
        Error::Corrupt(_)
    ));
    // a meta block over the TOC
    assert!(matches!(
        refused(
            |b| b[PACKAGES + 0x20..PACKAGES + 0x28].copy_from_slice(&0x90u64.to_le_bytes()),
            true
        ),
        Error::Corrupt(_)
    ));
    // an unknown codec, then codec flag
    let codec = |value: u8, at: usize| {
        move |b: &mut Vec<u8>| {
            let (_, files, _) = records(b);
            b[files + at] = value;
        }
    };
    assert!(matches!(
        refused(codec(2, 0x40), true),
        Error::Unsupported(_)
    ));
    assert!(matches!(
        refused(codec(1, 0x41), true),
        Error::Unsupported(_)
    ));
    // an extent past the end, then misaligned
    let extent = |delta: u64| {
        move |b: &mut Vec<u8>| {
            let (_, files, _) = records(b);
            let offset = u64_at(b, files + 0x10) + delta;
            b[files + 0x10..files + 0x18].copy_from_slice(&offset.to_le_bytes());
        }
    };
    assert!(matches!(refused(extent(1 << 40), true), Error::Corrupt(_)));
    assert!(matches!(refused(extent(1), true), Error::Corrupt(_)));
    // a child that is no node
    assert!(matches!(
        refused(
            |b| {
                let (_, _, slots) = records(b);
                b[slots..slots + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            },
            true
        ),
        Error::Corrupt(_)
    ));
    // a directory listing the root: a cycle
    assert!(matches!(
        refused(
            |b| {
                let (_, _, slots) = records(b);
                b[slots..slots + 4].copy_from_slice(&0u32.to_le_bytes());
            },
            true
        ),
        Error::Corrupt(_)
    ));
}

#[test]
fn an_extent_shared_by_two_codecs_is_refused() {
    // a raw file pointed at a zstd file's extent, which verify would read
    // twice, past the container's size
    let mut b = nup::game(true);
    let (_, files, _) = records(&b);
    let count = u64_at(&b, TOC + 0x10) as usize;
    let record = |i: usize| files + i * 0x50;
    let zstd = (0..count).find(|&i| b[record(i) + 0x40] == 1).unwrap();
    let raw = (0..count)
        .find(|&i| b[record(i) + 0x40] == 0 && u64_at(&b, record(i) + 0x08) > 0)
        .unwrap();
    let (offset, stored) = (
        u64_at(&b, record(zstd) + 0x10),
        u64_at(&b, record(zstd) + 0x18),
    );
    let at = record(raw);
    b[at + 0x08..at + 0x10].copy_from_slice(&stored.to_le_bytes());
    b[at + 0x10..at + 0x18].copy_from_slice(&offset.to_le_bytes());
    b[at + 0x18..at + 0x20].copy_from_slice(&stored.to_le_bytes());
    nup::rehash(&mut b);
    assert!(matches!(open(&b), Err(Error::Corrupt(_))));
}

#[test]
fn files_adding_up_to_more_than_a_tebibyte_are_refused() {
    // a zstd record may claim any size its frame decodes to
    for size in [u64::MAX, 2 << 40] {
        let mut bytes = nup::game(true);
        let (_, files, _) = records(&bytes);
        let mut at = files;
        while bytes[at + 0x40] != 1 {
            at += 0x50;
        }
        bytes[at + 0x08..at + 0x10].copy_from_slice(&size.to_le_bytes());
        nup::rehash(&mut bytes);
        assert!(matches!(open(&bytes), Err(Error::Unsupported(_))));
    }
}

#[test]
fn a_table_of_contents_too_large_to_hold_is_refused() {
    // a sparse file whose superblock claims a 300 MiB table of contents
    let mut bytes = nup::game(false);
    let toc_size: u64 = 300 << 20;
    let blob_offset = (TOC as u64 + toc_size).div_ceil(16) * 16;
    bytes[0x10..0x18].copy_from_slice(&toc_size.to_le_bytes());
    bytes[0x38..0x40].copy_from_slice(&blob_offset.to_le_bytes());
    bytes[0x40..0x48].copy_from_slice(&blob_offset.to_le_bytes());
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), &bytes);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(blob_offset)
        .unwrap();
    assert!(matches!(Nup::open(&path), Err(Error::Unsupported(_))));
}

#[test]
fn files_sharing_an_extent_must_share_their_size() {
    // level.bin and same.bin share one extent: tell one it's a byte longer
    let mut bytes = nup::game(true);
    let (_, files, _) = records(&bytes);
    let count = u64_at(&bytes, TOC + 0x10) as usize;
    let size = (b"oxyromon ".len() * 512) as u64;
    let shared = (0..count)
        .map(|i| files + i * 0x50)
        .filter(|&at| u64_at(&bytes, at + 0x08) == size)
        .nth(1)
        .unwrap();
    bytes[shared + 0x08..shared + 0x10].copy_from_slice(&(size + 1).to_le_bytes());
    nup::rehash(&mut bytes);
    let nup = open(&bytes).unwrap();
    assert!(matches!(nup.verify(&mut |_| {}), Err(Error::Corrupt(_))));
}

#[test]
fn one_container_reads_from_several_threads() {
    let nup = open(&nup::game(true)).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..8 {
                    nup.verify(&mut |_| {}).unwrap();
                }
            });
        }
    });
}

#[test]
fn names_windows_reads_as_paths_or_devices_are_refused() {
    for name in [
        "C:evil", "a:stream", ". .", "...", "CON", "con.txt", "Lpt1", "nul .bin",
    ] {
        let bytes = nup::build(
            &[Package::new(BASE, 1, 0).file(&format!("romfs/{name}"), b"x".to_vec())],
            false,
        );
        let dir = tempfile::tempdir().unwrap();
        let nup = Nup::open(&write(dir.path(), &bytes)).unwrap();
        let output = dir.path().join("base");
        assert!(
            matches!(nup.extract(0, &output, &mut |_| {}), Err(Error::Corrupt(_))),
            "{name}"
        );
        assert!(!output.exists());
    }
    // what merely looks like them is a name
    let bytes = nup::build(
        &[Package::new(BASE, 1, 0)
            .file("romfs/console.bin", b"x".to_vec())
            .file("romfs/.hidden", b"x".to_vec())
            .file("romfs/COM10", b"x".to_vec())],
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let nup = Nup::open(&write(dir.path(), &bytes)).unwrap();
    nup.extract(0, &dir.path().join("base"), &mut |_| {})
        .unwrap();
}

#[test]
fn a_second_base_is_refused() {
    let bytes = nup::build(&[Package::new(BASE, 1, 0), Package::new(BASE, 2, 0)], false);
    assert!(matches!(open(&bytes), Err(Error::Corrupt(_))));
}

#[test]
fn a_tree_too_deep_is_refused() {
    let path = format!("{}file", "d/".repeat(65));
    let bytes = nup::build(
        &[Package::new(BASE, 1, 0).file(&path, b"x".to_vec())],
        false,
    );
    assert!(matches!(open(&bytes), Err(Error::Corrupt(_))));
    let path = format!("{}file", "d/".repeat(64));
    let bytes = nup::build(
        &[Package::new(BASE, 1, 0).file(&path, b"x".to_vec())],
        false,
    );
    open(&bytes).unwrap();
}

#[test]
fn a_name_longer_than_any_file_system_takes_is_refused() {
    let name = "n".repeat(1025);
    let bytes = nup::build(
        &[Package::new(BASE, 1, 0).file(&format!("romfs/{name}"), b"x".to_vec())],
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let nup = Nup::open(&write(dir.path(), &bytes)).unwrap();
    let output = dir.path().join("base");
    assert!(matches!(
        nup.extract(0, &output, &mut |_| {}),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn records_may_all_name_the_whole_pool() {
    // each name points into the pool, kept once, not copied per record
    let mut bytes = nup::game(false);
    let (_, files, _) = records(&bytes);
    let pool_size = u64_at(&bytes, TOC + 0x20) as u32;
    let count = u64_at(&bytes, TOC + 0x10) as usize;
    for at in (0..count).map(|i| files + i * 0x50) {
        bytes[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
        bytes[at + 4..at + 8].copy_from_slice(&pool_size.to_le_bytes());
    }
    nup::rehash(&mut bytes);
    let nup = open(&bytes).unwrap();
    nup.verify(&mut |_| {}).unwrap();
}
