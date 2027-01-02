//! A Wii U title's own files through the C ABI: a disc's game partition and
//! an eShop title list and read as the title's decrypted tree, which an
//! emulator mounts as an unpacked title, with no key. A PS Vita game card's
//! files list and read alike.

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

#[test]
fn a_vita_card_lists_and_reads_its_game_partition_s_files() {
    use test_support::vita;

    let title = format!("app/{}", vita::TITLE_ID);
    let files = vec![
        (format!("{title}/eboot.bin"), vec![7u8; 70000]),
        (format!("{title}/sce_sys/param.sfo"), b"\0PSF".to_vec()),
        (format!("{title}/sce_pfs/files.db"), vec![1u8; 2048]),
        (format!("license/{title}/0123.rif"), vec![2u8; 512]),
    ];
    let mut dump = vita::vci(&[], 0)[..vita::SECTOR].to_vec();
    dump.extend(vita::game_card(&files).img);
    let dir = TempDir::new().unwrap();
    let vci = dir.path().join("Game.vci");
    std::fs::write(&vci, &dump).unwrap();
    let ore = dir.path().join("Game.ore");
    ore_rs::compress(&vci, &ore, &Options::default(), &[], &mut |_| {}).unwrap();

    // written without keys: as the card holds it, sce_pfs and all
    let ingot = open(&ore);
    let (got, dirs) = through_smelt(ingot);
    let mut expected = files.clone();
    expected.sort();
    assert!(got == expected);
    assert_eq!(
        dirs,
        [
            "app".to_string(),
            title.clone(),
            format!("{title}/sce_pfs"),
            format!("{title}/sce_sys"),
            "license".to_string(),
            "license/app".to_string(),
            format!("license/{title}"),
        ]
    );
    unsafe { smelt_close(ingot) };
}

#[test]
fn indexed_ds_files_and_a_bad_tree_checksum() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ore-rs/spec/vectors");
    let ingot = open(&dir.join("files.ore"));
    let (files, dirs) = through_smelt(ingot);
    assert!(dirs.contains(&"data/voice".to_string()));
    assert!(files.contains(&("data/voice/en".to_string(), b"hello".to_vec())));
    unsafe { smelt_close(ingot) };
    let ingot = open(&dir.join("files-bad-crc.ore"));
    let mut count = 0;
    assert_eq!(
        unsafe { smelt_tree_count(ingot, &mut count) },
        SmeltErr::SmeltErrCorrupt
    );
    unsafe { smelt_close(ingot) };
}

/// An ORE's bytes behind counted reads: each read's offset and length.
struct Counted {
    bytes: Vec<u8>,
    reads: std::sync::Mutex<Vec<(u64, usize)>>,
}

unsafe extern "C" fn counted_read(
    user: *mut std::ffi::c_void,
    offset: u64,
    buf: *mut u8,
    len: usize,
) -> i64 {
    let file = unsafe { &*user.cast::<Counted>() };
    file.reads.lock().unwrap().push((offset, len));
    let from = (offset as usize).min(file.bytes.len());
    let n = len.min(file.bytes.len() - from);
    unsafe { ptr::copy_nonoverlapping(file.bytes[from..].as_ptr(), buf, n) };
    n as i64
}

unsafe extern "C" fn counted_size(user: *mut std::ffi::c_void) -> i64 {
    unsafe { &*user.cast::<Counted>() }.bytes.len() as i64
}

#[test]
fn clones_share_an_index_loaded_once_and_not_on_open() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ore-rs/spec/vectors/files.ore");
    let bytes = std::fs::read(path).unwrap();
    // the index region starts with its magic, found once in the file
    let magic: Vec<usize> = bytes
        .windows(4)
        .enumerate()
        .filter(|(_, window)| *window == b"OFT1")
        .map(|(at, _)| at)
        .collect();
    let [index] = magic.as_slice() else {
        panic!("the index's magic {} times", magic.len());
    };
    let index = *index as u64;
    let file = Box::new(Counted {
        bytes,
        reads: Default::default(),
    });
    let file = &*file;
    let index_reads = || {
        file.reads
            .lock()
            .unwrap()
            .iter()
            .filter(|&&(offset, len)| offset <= index && index < offset + len as u64)
            .count()
    };
    let io = SmeltIo {
        user: ptr::from_ref(file).cast_mut().cast(),
        read: Some(counted_read),
        size: Some(counted_size),
        close: None,
        open_store: None,
    };
    let opts = OpenOptions {
        cache_bytes: 0,
        read_ahead: SMELT_READ_AHEAD_OFF,
        precache: 0,
        flags: 0,
    };
    let mut ingot = ptr::null_mut();
    assert_eq!(
        unsafe { smelt_open_io(&io, &opts, &mut ingot) },
        SmeltErr::SmeltOk
    );
    let mut clone = ptr::null_mut();
    assert_eq!(unsafe { smelt_clone(ingot, &mut clone) }, SmeltErr::SmeltOk);
    assert_eq!(index_reads(), 0, "the open read the index");

    let listed = through_smelt(clone);
    assert_eq!(index_reads(), 1);
    assert!(through_smelt(ingot) == listed);
    assert_eq!(index_reads(), 1, "each clone loaded the index");
    unsafe {
        smelt_close(clone);
        smelt_close(ingot);
    }
}

#[test]
fn switch_card_paths_distinguish_partitions() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../ore-rs/spec/vectors/switch-partitions.ore");
    let ingot = open(&path);
    let (files, _) = through_smelt(ingot);
    unsafe { smelt_close(ingot) };
    assert_eq!(files.len(), 6);
    for (root, expected) in [
        ("game.nca@1", "normal"),
        ("game.nca@2", "secure"),
        ("other.nca", "unique"),
    ] {
        assert!(files.contains(&(format!("{root}/exefs/main"), expected.as_bytes().to_vec())));
        assert!(files.contains(&(format!("{root}/romfs/sound"), b"music".to_vec())));
    }
}

#[test]
fn switch_files_without_the_optional_index() {
    for vector in ["switch.ore", "switch-hashes.ore"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ore-rs/spec/vectors")
            .join(vector);
        let ingot = open(&path);
        let (files, dirs) = through_smelt(ingot);
        let root = "00112233445566778899aabbccddeeff.nca";
        assert!(dirs.contains(&format!("{root}/romfs")));
        assert_eq!(
            files,
            vec![
                (format!("{root}/exefs/main"), b"program".to_vec()),
                (format!("{root}/romfs/sound"), b"music".to_vec())
            ]
        );
        unsafe { smelt_close(ingot) };
    }
}
