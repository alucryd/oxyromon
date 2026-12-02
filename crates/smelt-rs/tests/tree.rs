//! A Wii U title's own files through the C ABI: a disc's game partition and
//! an eShop title list and read as the title's decrypted tree, which an
//! emulator mounts as an unpacked title, with no key.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::ptr;

use ore_rs::Options;
use smelt::*;
use tempfile::TempDir;
use test_support::wiiu as wiiu_common;
use wiiu_common::{COMMON_KEY, DISC_KEY, VWII_KEY};

fn open(path: &Path) -> *mut Ingot {
    let path = CString::new(path.to_str().unwrap()).unwrap();
    let mut ingot = ptr::null_mut();
    assert_eq!(
        unsafe { smelt_open(path.as_ptr(), ptr::null(), &mut ingot) },
        SmeltErr::SmeltOk
    );
    ingot
}

/// The tree's files, read whole through `ingot` as C reads them, sorted,
/// and its directories in order.
fn through_smelt(ingot: *mut Ingot) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let mut count = 0;
    assert_eq!(
        unsafe { smelt_tree_count(ingot, &mut count) },
        SmeltErr::SmeltOk
    );
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for i in 0..count {
        // The path's length asked for first, the size given with it
        let (mut len, mut size, mut is_dir) = (0, 0, 0);
        assert_eq!(
            unsafe { smelt_tree_at(ingot, i, ptr::null_mut(), &mut len, &mut size, &mut is_dir) },
            SmeltErr::SmeltErrBufferTooSmall
        );
        let mut name = vec![0u8; len];
        assert_eq!(
            unsafe {
                smelt_tree_at(
                    ingot,
                    i,
                    name.as_mut_ptr().cast(),
                    &mut len,
                    &mut size,
                    &mut is_dir,
                )
            },
            SmeltErr::SmeltOk
        );
        let path = CStr::from_bytes_with_nul(&name)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if is_dir == 1 {
            assert_eq!(size, 0);
            let mut byte = [0u8];
            assert_eq!(
                unsafe { smelt_tree_read(ingot, i, 0, byte.as_mut_ptr(), 0) },
                SmeltErr::SmeltErrArgument
            );
            dirs.push(path);
            continue;
        }
        let mut bytes = vec![0u8; size as usize];
        assert_eq!(
            unsafe { smelt_tree_read(ingot, i, 0, bytes.as_mut_ptr(), bytes.len()) },
            SmeltErr::SmeltOk
        );
        // Not a byte past its end
        let mut byte = [0u8];
        assert_eq!(
            unsafe { smelt_tree_read(ingot, i, size, byte.as_mut_ptr(), 1) },
            SmeltErr::SmeltErrRange
        );
        files.push((path, bytes));
    }
    let (mut len, mut size, mut is_dir) = (0, 0, 0);
    assert_eq!(
        unsafe {
            smelt_tree_at(
                ingot,
                count,
                ptr::null_mut(),
                &mut len,
                &mut size,
                &mut is_dir,
            )
        },
        SmeltErr::SmeltErrRange
    );
    files.sort();
    (files, dirs)
}

/// `files` without their WUA folder, `folder`, sorted.
fn strip(folder: &str, files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = files
        .into_iter()
        .map(|(path, data)| (path[folder.len() + 1..].to_owned(), data))
        .collect();
    files.sort();
    files
}

#[test]
fn a_disc_reads_as_its_game_s_files_and_so_does_a_clone() {
    let dir = TempDir::new().unwrap();
    let wud = dir.path().join("Game.wud");
    std::fs::write(&wud, wiiu_common::wud()).unwrap();
    let ore = dir.path().join("Game.ore");
    let keys = [COMMON_KEY, DISC_KEY, VWII_KEY];
    ore_rs::compress(&wud, &ore, &Options::default(), &keys, &mut |_| {}).unwrap();

    let expected = strip(wiiu_common::FOLDER, wiiu_common::game_files().1);
    let ingot = open(&ore);
    let (files, dirs) = through_smelt(ingot);
    assert!(files == expected);
    assert_eq!(dirs, ["code", "content", "content/sub", "meta"]);

    let mut clone = ptr::null_mut();
    assert_eq!(unsafe { smelt_clone(ingot, &mut clone) }, SmeltErr::SmeltOk);
    unsafe { smelt_close(ingot) };
    assert!(through_smelt(clone).0 == expected);
    unsafe { smelt_close(clone) };
}

#[test]
fn a_title_reads_as_its_files_and_without_its_ticket_has_none() {
    let dir = TempDir::new().unwrap();
    let nus = dir.path().join("Update");
    std::fs::create_dir(&nus).unwrap();
    let expected = wiiu_common::nus(&nus);
    let ore = dir.path().join("Update.ore");
    ore_rs::compress(&nus, &ore, &Options::default(), &[COMMON_KEY], &mut |_| {}).unwrap();
    let ingot = open(&ore);
    let (files, dirs) = through_smelt(ingot);
    assert!(files == strip(wiiu_common::UPDATE_FOLDER, expected));
    assert_eq!(dirs, ["code", "content"]);
    unsafe { smelt_close(ingot) };

    std::fs::remove_file(nus.join("title.tik")).unwrap();
    let ore = dir.path().join("DLC.ore");
    ore_rs::compress(&nus, &ore, &Options::default(), &[], &mut |_| {}).unwrap();
    let ingot = open(&ore);
    let mut count = 1;
    assert_eq!(
        unsafe { smelt_tree_count(ingot, &mut count) },
        SmeltErr::SmeltOk
    );
    assert_eq!(count, 0);
    unsafe { smelt_close(ingot) };
}

#[test]
fn what_is_no_wii_u_title_has_no_tree() {
    let dir = TempDir::new().unwrap();
    let rom = dir.path().join("Game.gba");
    let mut bytes = vec![0u8; 0x10000];
    bytes[..4].copy_from_slice(b"rom!");
    std::fs::write(&rom, &bytes).unwrap();
    let ore = dir.path().join("Game.ore");
    let options = Options {
        platform: Some("gba"),
        ..Options::default()
    };
    ore_rs::compress(&rom, &ore, &options, &[], &mut |_| {}).unwrap();
    let ingot = open(&ore);
    let mut count = 1;
    assert_eq!(
        unsafe { smelt_tree_count(ingot, &mut count) },
        SmeltErr::SmeltOk
    );
    assert_eq!(count, 0);
    unsafe { smelt_close(ingot) };
}
