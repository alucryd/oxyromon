//! An ORE read through a frontend's own file access, `smelt_open_io`, as a
//! VFS gives it: the same bytes as by path, each failure its error code,
//! and the VFS closed once, whatever happens.

use std::ffi::c_void;
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ore_rs::Options;
use smelt::*;
use tempfile::TempDir;

/// How a VFS file misbehaves.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// `read` fails.
    Read,
    /// `read` claims a byte more than it was asked for.
    OverRead,
    /// `size` fails.
    Size,
}

/// A VFS file: the ORE's bytes in memory, how it misbehaves, and a count
/// of its closes.
struct Vfs {
    bytes: Vec<u8>,
    fault: Fault,
    closed: Arc<AtomicUsize>,
}

unsafe extern "C" fn read(user: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> i64 {
    let vfs = unsafe { &*(user as *const Vfs) };
    if vfs.fault == Fault::Read {
        return -1;
    }
    let start = (offset as usize).min(vfs.bytes.len());
    let n = len.min(vfs.bytes.len() - start);
    unsafe { ptr::copy_nonoverlapping(vfs.bytes[start..].as_ptr(), buf, n) };
    if vfs.fault == Fault::OverRead {
        return len as i64 + 1;
    }
    n as i64
}

unsafe extern "C" fn size(user: *mut c_void) -> i64 {
    let vfs = unsafe { &*(user as *const Vfs) };
    if vfs.fault == Fault::Size {
        return -1;
    }
    vfs.bytes.len() as i64
}

unsafe extern "C" fn close(user: *mut c_void) {
    let vfs = unsafe { Box::from_raw(user as *mut Vfs) };
    vfs.closed.fetch_add(1, Ordering::SeqCst);
}

/// Open `bytes` through a VFS, with `opts`; the count of its closes.
fn open(
    bytes: Vec<u8>,
    fault: Fault,
    opts: *const OpenOptions,
) -> (Result<*mut Ingot, SmeltErr>, Arc<AtomicUsize>) {
    let closed = Arc::new(AtomicUsize::new(0));
    let vfs = Box::new(Vfs {
        bytes,
        fault,
        closed: closed.clone(),
    });
    let io = SmeltIo {
        user: Box::into_raw(vfs).cast(),
        read: Some(read),
        size: Some(size),
        close: Some(close),
    };
    let mut ingot = ptr::null_mut();
    let result = match unsafe { smelt_open_io(&io, opts, &mut ingot) } {
        SmeltErr::SmeltOk => Ok(ingot),
        error => Err(error),
    };
    (result, closed)
}

/// A ROM of 96 KiB, compressed to an ORE in `dir`: its bytes and the ORE's.
fn ore(dir: &Path) -> (Vec<u8>, Vec<u8>) {
    let mut state = 7u64;
    let rom: Vec<u8> = (0..96 << 10)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 56) as u8
        })
        .collect();
    let input = dir.join("Game (USA).nes");
    std::fs::write(&input, &rom).unwrap();
    let ore = dir.join("game.ore");
    let options = Options {
        platform: Some("nes"),
        ..Options::default()
    };
    ore_rs::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
    (rom, std::fs::read(ore).unwrap())
}

/// Off, so the closes counted are the test's own, not a worker's late one.
const NO_THREADS: OpenOptions = OpenOptions {
    cache_bytes: 0,
    read_ahead: SMELT_READ_AHEAD_OFF,
    precache: 0,
    flags: 0,
};

#[test]
fn an_ore_reads_through_a_vfs_as_by_path_and_closes_it_once() {
    let dir = TempDir::new().unwrap();
    let (rom, ore) = ore(dir.path());
    let (ingot, closed) = open(ore, Fault::None, &NO_THREADS);
    let ingot = ingot.unwrap();
    let mut back = vec![0u8; rom.len()];
    assert_eq!(
        unsafe { smelt_read(ingot, 0, back.as_mut_ptr(), back.len()) },
        SmeltErr::SmeltOk
    );
    assert!(back == rom);

    // A clone reads through the same VFS, which closes after both
    let mut clone = ptr::null_mut();
    assert_eq!(unsafe { smelt_clone(ingot, &mut clone) }, SmeltErr::SmeltOk);
    unsafe { smelt_close(ingot) };
    assert_eq!(closed.load(Ordering::SeqCst), 0);
    let mut window = [0u8; 4096];
    assert_eq!(
        unsafe { smelt_read(clone, 0x8000, window.as_mut_ptr(), window.len()) },
        SmeltErr::SmeltOk
    );
    assert!(window[..] == rom[0x8000..0x9000]);
    unsafe { smelt_close(clone) };
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn defaults_read_through_a_vfs_too() {
    let dir = TempDir::new().unwrap();
    let (rom, ore) = ore(dir.path());
    let (ingot, closed) = open(ore, Fault::None, ptr::null());
    let ingot = ingot.unwrap();
    let mut back = vec![0u8; rom.len()];
    for at in (0..rom.len()).step_by(4096) {
        assert_eq!(
            unsafe { smelt_read(ingot, at as u64, back[at..].as_mut_ptr(), 4096) },
            SmeltErr::SmeltOk
        );
    }
    assert!(back == rom);
    unsafe { smelt_close(ingot) };
    // A read-ahead worker may close it a moment later
    for _ in 0..200 {
        if closed.load(Ordering::SeqCst) == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failing_vfs_is_an_io_error_and_still_closed() {
    let dir = TempDir::new().unwrap();
    let (_, ore) = ore(dir.path());
    let (ingot, closed) = open(ore, Fault::Read, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrIo));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_read_claiming_more_than_asked_is_an_io_error_and_still_closed() {
    let dir = TempDir::new().unwrap();
    let (_, ore) = ore(dir.path());
    let (ingot, closed) = open(ore, Fault::OverRead, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrIo));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failing_size_is_an_io_error_and_still_closed() {
    let dir = TempDir::new().unwrap();
    let (_, ore) = ore(dir.path());
    let (ingot, closed) = open(ore, Fault::Size, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrIo));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn what_is_no_ore_through_a_vfs_is_refused_and_closed() {
    let (ingot, closed) = open(vec![0; 4096], Fault::None, &NO_THREADS);
    assert!(ingot.is_err());
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_thin_ore_through_a_vfs_is_a_missing_store() {
    let dir = TempDir::new().unwrap();
    let store = dir.path().join(".ore-store");
    ore_rs::create_store(&store, &Default::default()).unwrap();
    let input = dir.path().join("Game (USA).nes");
    std::fs::write(&input, vec![0x5A; 64 << 10]).unwrap();
    let ore = dir.path().join("game.ore");
    let options = Options {
        platform: Some("nes"),
        ..Options::default()
    };
    ore_rs::compress_to_store(&input, &ore, &store, &options, &[], &mut |_| {}).unwrap();
    let (ingot, closed) = open(std::fs::read(ore).unwrap(), Fault::None, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrMissingStore));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_missing_callback_is_refused_and_still_closed() {
    let closed = Arc::new(AtomicUsize::new(0));
    let vfs = Box::new(Vfs {
        bytes: Vec::new(),
        fault: Fault::None,
        closed: closed.clone(),
    });
    let io = SmeltIo {
        user: Box::into_raw(vfs).cast(),
        read: None,
        size: Some(size),
        close: Some(close),
    };
    let mut ingot = ptr::null_mut();
    assert_eq!(
        unsafe { smelt_open_io(&io, ptr::null(), &mut ingot) },
        SmeltErr::SmeltErrArgument
    );
    assert_eq!(closed.load(Ordering::SeqCst), 1);
    assert_eq!(
        unsafe { smelt_open_io(ptr::null(), ptr::null(), &mut ingot) },
        SmeltErr::SmeltErrArgument
    );
}
