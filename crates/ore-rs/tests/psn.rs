//! A PlayStation Network package, its data region decrypted under the key
//! of the format, and its licence beside it, come back byte for byte:
//! through the whole file, through reads at unaligned offsets inside the
//! decrypted region, and with no keyring in sight, since the key is a
//! constant the reader ships. A package of an unknown revision stays as
//! served, and says so.

#![cfg(feature = "write")]

use ore_rs::{DecryptPolicy, Options, Reader};
use tempfile::TempDir;
use test_support::ps3;

/// The staged folder of one entry, as the DAT names its files: the
/// package as the CDN served it, the licence by its content ID.
fn stage(dir: &TempDir, package: &ps3::Package, rap: bool) -> std::path::PathBuf {
    let folder = dir.path().join("Vector Test");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Vector Test.pkg"), &package.bytes).unwrap();
    if rap {
        std::fs::write(
            folder.join(format!("{}.rap", ps3::PKG_CONTENT_ID)),
            ps3::RAP,
        )
        .unwrap();
    }
    folder
}

/// The logical stream: the package, then its licence as its second member.
fn logical(package: &ps3::Package, rap: bool) -> Vec<u8> {
    let mut want = package.bytes.clone();
    if rap {
        want.extend(ps3::RAP);
    }
    want
}

fn round_trip(dir: &TempDir, package: &ps3::Package, rap: bool) -> std::path::PathBuf {
    let folder = stage(dir, package, rap);
    let ore = dir.path().join("Vector Test.ore");
    // no keys: the object names its key and the reader resolves it
    let stats = ore_rs::compress(&folder, &ore, &Options::default(), &[], &mut |_| {}).unwrap();
    assert_eq!(stats.input_size, logical(package, rap).len() as u64);
    let mut reader = Reader::open(&ore).unwrap();
    assert!(reader.is_package());
    assert_eq!(reader.platform(), "ps3");
    assert_eq!(reader.size(), logical(package, rap).len() as u64);
    // whole, and in pieces that start anywhere, inside the decrypted
    // region above all: its counter follows from the offset alone
    let want = logical(package, rap);
    let mut got = vec![0; want.len()];
    reader.read_at(0, &mut got).unwrap();
    assert_eq!(got, want);
    let data = ps3::PKG_DATA_OFFSET..ps3::PKG_DATA_OFFSET + package.plaintext.len();
    for at in [
        0usize,
        1,
        ps3::PKG_DATA_OFFSET - 1,
        ps3::PKG_DATA_OFFSET,
        ps3::PKG_DATA_OFFSET + 3,
        ps3::PKG_DATA_OFFSET + 15,
        ps3::PKG_DATA_OFFSET + 16,
        ps3::PKG_DATA_OFFSET + 17,
        ((data.start + data.end) / 2) | 1,
        data.end - 1,
        data.end,
        data.end + 1,
        want.len() - 1,
    ] {
        let len = 40.min(want.len() - at);
        let mut piece = vec![0xAA; len];
        reader.read_at(at as u64, &mut piece).unwrap();
        assert_eq!(piece, want[at..at + len], "at {at}");
    }
    // and out to files: with its licence a folder of the two, without it
    // the package itself
    let out = dir.path().join("out");
    ore_rs::decompress(&ore, &out, &mut |_| {}).unwrap();
    if rap {
        assert_eq!(
            std::fs::read(out.join("Vector Test.pkg")).unwrap(),
            package.bytes
        );
        assert_eq!(
            std::fs::read(out.join(format!("{}.rap", ps3::PKG_CONTENT_ID))).unwrap(),
            ps3::RAP
        );
    } else {
        assert_eq!(std::fs::read(&out).unwrap(), package.bytes);
    }
    ore
}

#[test]
fn a_package_and_its_license_round_trip_with_no_keyring() {
    let dir = TempDir::new().unwrap();
    let package = ps3::package(0x8000);
    let ore = round_trip(&dir, &package, true);
    // decrypted, so the region is stored in the clear, and the object
    // says so
    let reader = Reader::inspect(&ore).unwrap();
    assert_eq!(
        reader.decrypt_policy(),
        Some(DecryptPolicy::StoredDecrypted)
    );
    // each file is known by the hashes the DAT lists it by
    let names: Vec<&str> = reader.identity().map(|(view, _, _)| view).collect();
    assert!(names.contains(&"logical"));
    assert!(names.contains(&"Vector Test.pkg"));
    assert!(names.contains(&"BLES00-VEC000000_00-VECTORTESTPKG000.rap"));
    // and the two are a set, so a ROM manager treats it as one game
    assert!(reader.is_set());
    assert!(reader.is_folder());
    let files = reader.files().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].0, "Vector Test.pkg");
    assert_eq!(files[1].0, "BLES00-VEC000000_00-VECTORTESTPKG000.rap");
}

#[test]
fn a_package_without_its_license_converts_on_its_own() {
    let dir = TempDir::new().unwrap();
    let package = ps3::package(0x8000);
    round_trip(&dir, &package, false);
    // one file is no set: it comes back as the package itself
    let ore = dir.path().join("Vector Test.ore");
    let reader = Reader::inspect(&ore).unwrap();
    assert!(!reader.is_set());
}

#[test]
fn a_package_of_an_unknown_revision_stays_as_served() {
    let dir = TempDir::new().unwrap();
    // a debug package: revision 0, whose keystream the code does not have
    let package = ps3::package(0x0000);
    let ore = round_trip(&dir, &package, false);
    let reader = Reader::inspect(&ore).unwrap();
    assert_eq!(
        reader.decrypt_policy(),
        Some(DecryptPolicy::StoredEncrypted)
    );
}

#[test]
fn a_package_the_retail_key_does_not_open_stays_as_served() {
    let dir = TempDir::new().unwrap();
    // a retail header over a region under another key, as an IDU package
    // is: its first item entry, as served, is another keystream's
    let mut package = ps3::package(0x8000);
    for byte in &mut package.bytes[ps3::PKG_DATA_OFFSET..ps3::PKG_DATA_OFFSET + 32] {
        *byte ^= 0xFF;
    }
    let ore = round_trip(&dir, &package, false);
    let reader = Reader::inspect(&ore).unwrap();
    assert_eq!(
        reader.decrypt_policy(),
        Some(DecryptPolicy::StoredEncrypted)
    );
}

#[test]
fn a_package_shorter_than_its_header_promises_is_refused() {
    let dir = TempDir::new().unwrap();
    // a download cut short: the header still counts the whole package
    let mut package = ps3::package(0x8000);
    package.bytes.truncate(package.bytes.len() - 1);
    let folder = stage(&dir, &package, false);
    let ore = dir.path().join("Vector Test.ore");
    let result = ore_rs::compress(&folder, &ore, &Options::default(), &[], &mut |_| {});
    assert!(
        matches!(result, Err(ore_rs::Error::Corrupt(_))),
        "{result:?}"
    );
    assert!(!ore.exists());
}

#[test]
fn the_decrypted_region_compresses_where_the_encrypted_one_does_not() {
    let dir = TempDir::new().unwrap();
    // the same region length twice: a letter repeated, which stored in
    // the clear costs nothing, and noise, which under its encryption is
    // incompressible and stays its own weight
    let flat = ps3::assemble_package(0x8000, 0, vec![0x41; 1 << 20]);
    let solid = ps3::assemble_package(0x8000, 0, test_support::ps3::noise(1 << 20, 33));
    let mut ores = Vec::new();
    for (i, package) in [&flat, &solid].iter().enumerate() {
        let folder = dir.path().join(format!("Entry {i}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Entry.pkg"), &package.bytes).unwrap();
        let ore = dir.path().join(format!("Entry {i}.ore"));
        ore_rs::compress(&folder, &ore, &Options::default(), &[], &mut |_| {}).unwrap();
        ores.push(ore);
    }
    let opened = std::fs::metadata(&ores[0]).unwrap().len();
    let sealed = std::fs::metadata(&ores[1]).unwrap().len();
    assert!(
        opened < sealed / 100,
        "a region of one letter weighed {opened} against {sealed}"
    );
    // and the flat one still comes back exactly: one file, no licence
    let out = dir.path().join("flat-out");
    ore_rs::decompress(&ores[0], &out, &mut |_| {}).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), flat.bytes);
}
