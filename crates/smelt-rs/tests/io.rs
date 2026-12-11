//! An ORE read through a frontend's own file access, `smelt_open_io`, as a
//! VFS gives it: the same bytes as by path, each failure its error code,
//! and the VFS closed once, whatever happens.

use std::ffi::c_void;
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::ThreadId;
use std::time::Duration;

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

/// What the test sees of a VFS file's callbacks, outliving its close.
struct Probe {
    closed: AtomicUsize,
    /// A read is running.
    reading: AtomicBool,
    /// Callbacks that started while another ran.
    overlaps: AtomicUsize,
    /// Reads from a thread other than the one that opened it.
    background: AtomicUsize,
    /// `close` called while a read ran.
    closed_reading: AtomicBool,
    opener: ThreadId,
}

impl Probe {
    fn closed(&self) -> usize {
        self.closed.load(Ordering::SeqCst)
    }

    /// Wait for a worker winding down to close it.
    fn wait_closed(&self) {
        for _ in 0..500 {
            if self.closed() > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A VFS file: the ORE's bytes in memory, how it misbehaves, whether it
/// reads slowly, as over a network, and its probe.
struct Vfs {
    bytes: Vec<u8>,
    fault: Fault,
    slow: bool,
    probe: Arc<Probe>,
}

unsafe extern "C" fn read(user: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> i64 {
    let vfs = unsafe { &*(user as *const Vfs) };
    let probe = &vfs.probe;
    if probe.reading.swap(true, Ordering::SeqCst) {
        probe.overlaps.fetch_add(1, Ordering::SeqCst);
    }
    if std::thread::current().id() != probe.opener {
        probe.background.fetch_add(1, Ordering::SeqCst);
    }
    if vfs.slow {
        std::thread::sleep(Duration::from_millis(20));
    }
    let n = if vfs.fault == Fault::Read {
        -1
    } else {
        let start = (offset as usize).min(vfs.bytes.len());
        let n = len.min(vfs.bytes.len() - start);
        unsafe { ptr::copy_nonoverlapping(vfs.bytes[start..].as_ptr(), buf, n) };
        if vfs.fault == Fault::OverRead {
            len as i64 + 1
        } else {
            n as i64
        }
    };
    probe.reading.store(false, Ordering::SeqCst);
    n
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
    if vfs.probe.reading.load(Ordering::SeqCst) {
        vfs.probe.closed_reading.store(true, Ordering::SeqCst);
    }
    vfs.probe.closed.fetch_add(1, Ordering::SeqCst);
}

/// A VFS file over `bytes`, misbehaving as `fault`, and its probe.
fn vfs(bytes: Vec<u8>, fault: Fault, slow: bool) -> (SmeltIo, Arc<Probe>) {
    let probe = Arc::new(Probe {
        closed: AtomicUsize::new(0),
        reading: AtomicBool::new(false),
        overlaps: AtomicUsize::new(0),
        background: AtomicUsize::new(0),
        closed_reading: AtomicBool::new(false),
        opener: std::thread::current().id(),
    });
    let vfs = Box::new(Vfs {
        bytes,
        fault,
        slow,
        probe: probe.clone(),
    });
    let io = SmeltIo {
        user: Box::into_raw(vfs).cast(),
        read: Some(read),
        size: Some(size),
        close: Some(close),
    };
    (io, probe)
}

/// Open `bytes` through a VFS, with `opts`; its probe.
fn open_slow(
    bytes: Vec<u8>,
    fault: Fault,
    slow: bool,
    opts: *const OpenOptions,
) -> (Result<*mut Ingot, SmeltErr>, Arc<Probe>) {
    let (io, probe) = vfs(bytes, fault, slow);
    let mut ingot = ptr::null_mut();
    let result = match unsafe { smelt_open_io(&io, opts, &mut ingot) } {
        SmeltErr::SmeltOk => Ok(ingot),
        error => Err(error),
    };
    (result, probe)
}

fn open(
    bytes: Vec<u8>,
    fault: Fault,
    opts: *const OpenOptions,
) -> (Result<*mut Ingot, SmeltErr>, Arc<Probe>) {
    open_slow(bytes, fault, false, opts)
}

/// A ROM of 96 KiB, compressed to an ORE in `dir`: its bytes and the ORE's.
fn ore(dir: &Path) -> (Vec<u8>, Vec<u8>) {
    ore_of(dir, 96 << 10)
}

/// A ROM of `len` bytes, compressed to an ORE in `dir`.
fn ore_of(dir: &Path, len: usize) -> (Vec<u8>, Vec<u8>) {
    let mut state = 7u64;
    let rom: Vec<u8> = (0..len)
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
    let (ingot, probe) = open(ore, Fault::None, &NO_THREADS);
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
    assert_eq!(probe.closed(), 0);
    let mut window = [0u8; 4096];
    assert_eq!(
        unsafe { smelt_read(clone, 0x8000, window.as_mut_ptr(), window.len()) },
        SmeltErr::SmeltOk
    );
    assert!(window[..] == rom[0x8000..0x9000]);
    unsafe { smelt_close(clone) };
    assert_eq!(probe.closed(), 1);
}

/// Read `rom` back through `ingot` 64 KiB at a time, from the start or,
/// against a precache reading from the start, from the end.
fn read_back(ingot: *mut Ingot, rom: &[u8], backwards: bool) {
    let mut back = vec![0u8; rom.len()];
    let mut starts: Vec<usize> = (0..rom.len()).step_by(64 << 10).collect();
    if backwards {
        starts.reverse();
    }
    for at in starts {
        let len = (64 << 10).min(rom.len() - at);
        assert_eq!(
            unsafe { smelt_read(ingot, at as u64, back[at..].as_mut_ptr(), len) },
            SmeltErr::SmeltOk
        );
    }
    assert!(back == rom);
}

/// Several groups, so a worker has some to read ahead of the playhead.
const MULTI_GROUP: usize = 3 << 20;

#[test]
fn a_read_ahead_worker_reads_through_the_vfs_one_call_at_a_time() {
    let dir = TempDir::new().unwrap();
    let (rom, ore) = ore_of(dir.path(), MULTI_GROUP);
    let (ingot, probe) = open_slow(ore, Fault::None, true, ptr::null());
    let ingot = ingot.unwrap();
    read_back(ingot, &rom, false);
    unsafe { smelt_close(ingot) };
    probe.wait_closed();
    assert!(
        probe.background.load(Ordering::SeqCst) > 0,
        "no worker read"
    );
    assert_eq!(probe.overlaps.load(Ordering::SeqCst), 0);
    assert!(!probe.closed_reading.load(Ordering::SeqCst));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn a_precache_reads_through_the_vfs_one_call_at_a_time() {
    let dir = TempDir::new().unwrap();
    let (rom, ore) = ore_of(dir.path(), MULTI_GROUP);
    let opts = OpenOptions {
        read_ahead: SMELT_READ_AHEAD_OFF,
        precache: 1,
        ..NO_THREADS
    };
    let (ingot, probe) = open_slow(ore, Fault::None, true, &opts);
    let ingot = ingot.unwrap();
    // The precache reads from the start while the caller reads from the
    // end: without the lock, their calls would meet
    read_back(ingot, &rom, true);
    for _ in 0..500 {
        if probe.background.load(Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    unsafe { smelt_close(ingot) };
    probe.wait_closed();
    assert!(
        probe.background.load(Ordering::SeqCst) > 0,
        "no precache read"
    );
    assert_eq!(probe.overlaps.load(Ordering::SeqCst), 0);
    assert!(!probe.closed_reading.load(Ordering::SeqCst));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn clones_on_two_threads_never_call_the_vfs_at_once() {
    let dir = TempDir::new().unwrap();
    let (rom, ore) = ore_of(dir.path(), MULTI_GROUP);
    let (ingot, probe) = open_slow(ore, Fault::None, true, &NO_THREADS);
    let ingot = ingot.unwrap();
    let mut clone = ptr::null_mut();
    assert_eq!(unsafe { smelt_clone(ingot, &mut clone) }, SmeltErr::SmeltOk);
    // Each its own thread's, as smelt_clone is for; raw pointers cross as
    // addresses
    let rom = Arc::new(rom);
    let threads: Vec<_> = [ingot as usize, clone as usize]
        .into_iter()
        .enumerate()
        .map(|(i, ingot)| {
            let rom = rom.clone();
            std::thread::spawn(move || {
                read_back(ingot as *mut Ingot, &rom, i == 1);
                unsafe { smelt_close(ingot as *mut Ingot) };
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(probe.overlaps.load(Ordering::SeqCst), 0);
    assert!(!probe.closed_reading.load(Ordering::SeqCst));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn a_failing_vfs_is_an_io_error_and_still_closed() {
    let dir = TempDir::new().unwrap();
    let (_, ore) = ore(dir.path());
    let (ingot, probe) = open(ore, Fault::Read, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrIo));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn a_read_claiming_more_than_asked_is_an_io_error_and_still_closed() {
    let dir = TempDir::new().unwrap();
    let (_, ore) = ore(dir.path());
    let (ingot, probe) = open(ore, Fault::OverRead, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrIo));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn a_failing_size_is_an_io_error_and_still_closed() {
    let dir = TempDir::new().unwrap();
    let (_, ore) = ore(dir.path());
    let (ingot, probe) = open(ore, Fault::Size, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrIo));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn what_is_no_ore_through_a_vfs_is_refused_and_closed() {
    let (ingot, probe) = open(vec![0; 4096], Fault::None, &NO_THREADS);
    assert!(ingot.is_err());
    assert_eq!(probe.closed(), 1);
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
    let (ingot, probe) = open(std::fs::read(ore).unwrap(), Fault::None, &NO_THREADS);
    assert_eq!(ingot, Err(SmeltErr::SmeltErrMissingStore));
    assert_eq!(probe.closed(), 1);
}

#[test]
fn a_missing_callback_is_refused_and_still_closed() {
    let (mut io, probe) = vfs(Vec::new(), Fault::None, false);
    io.read = None;
    let mut ingot = ptr::null_mut();
    assert_eq!(
        unsafe { smelt_open_io(&io, ptr::null(), &mut ingot) },
        SmeltErr::SmeltErrArgument
    );
    assert_eq!(probe.closed(), 1);
    assert_eq!(
        unsafe { smelt_open_io(ptr::null(), ptr::null(), &mut ingot) },
        SmeltErr::SmeltErrArgument
    );
}

#[test]
fn a_null_out_is_refused_and_still_closed() {
    let (io, probe) = vfs(Vec::new(), Fault::None, false);
    assert_eq!(
        unsafe { smelt_open_io(&io, ptr::null(), ptr::null_mut()) },
        SmeltErr::SmeltErrArgument
    );
    assert_eq!(probe.closed(), 1);
}
