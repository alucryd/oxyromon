// SPDX-License-Identifier: MIT OR Apache-2.0
//! smelt, the ORE reader library: ore-rs's reader behind a C ABI, so an
//! emulator reads an ORE as the disc or ROM it holds, at any offset, with no
//! temporary file. ore is unrefined iron; smelting refines it.
//!
//! Two views of an ORE. The byte view, for everything: open, clone, close,
//! the size, the platform and the hashes of what it holds, and reads. The
//! drive view, for a CD: its tracks, whole 2,352-byte sectors by LBA as a
//! drive reads them, and the Q subchannel its SBI replaces, libcrypt's.
//! A Wii U eShop title's byte view is its folder's files end to end: its
//! files say where each lies in it, and its ticket, kept apart, comes whole.
//!
//! An ingot belongs to one thread at a time: [`Reader::read_at`] caches what
//! it decodes, so every read changes it. [`smelt_clone`] gives another
//! thread an ingot of its own over the same file and store, rather than a
//! lock inside serialising an emulator's drive thread against the rest.
//! One thread, that is, of yours: an ingot runs a read-ahead worker of its
//! own once reads run sequential, decoding the groups ahead into the shared
//! cache so an FMV crosses into bytes that already came back. The worker
//! shares nothing with the caller but the cache, and dies when the ingot
//! closes; a frontend whose reads go through callbacks it cannot answer
//! twice asks [`OpenOptions`] for [`SMELT_READ_AHEAD_OFF`].
//!
//! No ABI is stable before ORE's specification is; [`smelt_version`] says
//! which build a host has.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use ore_rs::{Error, Reader, Source, StoreFiles, Track, TrackMode, TreeEntry};

/// What a call came to.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmeltErr {
    SmeltOk = 0,
    /// A pointer NULL, a path not UTF-8, or options not understood.
    SmeltErrArgument = 1,
    /// The file could not be read.
    SmeltErrIo = 2,
    /// The file is no ORE.
    SmeltErrNotOre = 3,
    /// An ORE this build cannot read, or a hash it does not record.
    SmeltErrUnsupported = 4,
    /// The ORE, or its store, is damaged.
    SmeltErrCorrupt = 5,
    /// A thin ORE whose store is not found above it, or is another.
    SmeltErrMissingStore = 6,
    /// A read past the end of what the ORE holds.
    SmeltErrRange = 7,
    /// The buffer is smaller than the length now in `*len`.
    SmeltErrBufferTooSmall = 8,
    /// smelt itself failed; the ingot should be closed.
    SmeltErrPanic = 9,
}

/// What a CD track's sectors hold.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmeltTrackMode {
    SmeltTrackAudio = 0,
    SmeltTrackMode1 = 1,
    SmeltTrackMode2 = 2,
}

/// A CD track, as its cue sheet and the ORE give it. LBAs count from
/// 00:02:00, and a GD-ROM's high-density area starts at LBA 45,000.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SmeltTrack {
    pub number: u8,
    /// In a GD-ROM's high-density area: 1, or 0.
    pub high_density: u8,
    /// Its Q subchannel's control bits, the high nibble of Q's first
    /// byte: its cue sheet's FLAGS, 4CH 0x8, DCP 0x2, PRE 0x1, and 0x4
    /// for a data track.
    pub control: u8,
    pub mode: SmeltTrackMode,
    /// Where its index 01 lies.
    pub lba: u32,
    /// The sectors of pregap held before index 01, from `lba - pregap`.
    pub pregap: u32,
    /// Its sectors from index 01 to its end.
    pub sectors: u32,
    /// Where its first sector, its pregap's if held, starts in the byte
    /// view, in bytes.
    pub offset: u64,
}

/// The bytes of a raw CD sector, which smelt_read_sectors gives a sector.
pub const SMELT_SECTOR: u32 = 2352;

use SmeltErr::*;

/// Options to [`smelt_open`]; pass NULL to take every default.
#[repr(C)]
pub struct OpenOptions {
    /// Bytes each cache of decoded groups the ingot keeps in memory: a
    /// thin ORE caches its own groups and its store's apart, so the
    /// memory can reach twice this. 0 is the default, 32 MiB. Android
    /// frontends over a slow share want less.
    pub cache_bytes: u32,
    /// Groups the read-ahead worker keeps decoded past sequential reads,
    /// so an FMV or a music track crosses into bytes that already came
    /// back. 0 is the default, 4. SMELT_READ_AHEAD_OFF reads with the
    /// caller's thread alone: the worker calls the read path from a
    /// thread of its own, and a frontend whose reads go through callbacks
    /// it cannot answer twice — a VFS — wants this.
    pub read_ahead: u32,
    /// 1 brings the whole ingot's compressed groups into memory on a
    /// background thread after the open, so a game that seeks pays its
    /// round trips once rather than per group. Memory grows by about
    /// the file's size, not the disc's, and decoding still runs through
    /// the cache; a thin ORE brings the store groups its chunks lie in
    /// and no others. Poll it with `smelt_precache_progress`. 0, the
    /// default, starts nothing.
    pub precache: u32,
    /// `SMELT_OPEN_*` bits; 0 for none. A bit this build does not know
    /// fails the open with SMELT_ERR_ARGUMENT.
    pub flags: u32,
}

/// An `OpenOptions.read_ahead` that starts no worker.
pub const SMELT_READ_AHEAD_OFF: u32 = u32::MAX;

/// Expose stored plaintext in the byte view for PS3 disc regions,
/// Vita PFS files, Switch NCA headers and CTR sections, and 3DS NCCHs.
/// Decrypted NCCHs have NoCrypto set. Layers left encrypted stay encrypted.
/// Raw ranges and the original image's identity remain unchanged.
pub const SMELT_OPEN_DECRYPTED: u32 = 1;

/// A frontend's own file access, for [`smelt_open_io`]: an ORE it reaches
/// through a VFS, an Android content URI or HTTP, rather than a path, and
/// a thin one's store. The callbacks of an ORE and of every store file it
/// opens are never called at once, but may be called from smelt's
/// threads: a frontend that must answer on its own thread opens with
/// SMELT_READ_AHEAD_OFF and no precache.
#[repr(C)]
pub struct SmeltIo {
    /// Handed back to every callback; smelt never looks inside.
    pub user: *mut c_void,
    /// Read up to `len` bytes at `offset` into `buf`: the count read, fewer
    /// only at the end of the file, 0 there; negative on an error.
    pub read: Option<
        unsafe extern "C" fn(user: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> i64,
    >,
    /// The ORE's size in bytes; negative on an error.
    pub size: Option<unsafe extern "C" fn(user: *mut c_void) -> i64>,
    /// Called once nothing reads through `user` any more: the last ingot
    /// over it, clones included, closed, or the open failed; NULL for
    /// none.
    pub close: Option<unsafe extern "C" fn(user: *mut c_void)>,
    /// Open the file `name` of the store a thin ORE's chunks lie in, the
    /// nearest `.ore-store` up from the ORE as the frontend sees it:
    /// `store.index`, `store.index.copy`, or a segment such as
    /// `segment-000001.ores`. It fills `file` with that file's own `user`,
    /// `read`, `size` and `close`, and returns 0; anything else when there
    /// is no such file. Called with the ORE's `user`, which stays smelt's
    /// while any store file is open: the ORE's `close` comes after every
    /// store file's. NULL for none: a thin ORE then fails with
    /// SMELT_ERR_MISSING_STORE, as it does when neither index opens or the
    /// store is another one; a segment that does not open fails the read
    /// that needs it, with SMELT_ERR_IO. A store file's own `open_store`
    /// is ignored.
    pub open_store: Option<
        unsafe extern "C" fn(user: *mut c_void, name: *const c_char, file: *mut SmeltIo) -> i32,
    >,
}

/// An [`SmeltIo`] as ore-rs reads it.
struct Callbacks {
    io: SmeltIo,
    /// Serialises the callbacks of an ORE and of its store's files, so the
    /// frontend never answers two at once.
    lock: Arc<Mutex<()>>,
    /// A store file's ORE, kept until the file's close has run: the
    /// ORE's close comes after its store files'.
    _ore: Option<Arc<Callbacks>>,
}

// SAFETY: the callbacks run one at a time, under `lock`, and the caller
// vouches for `user` being usable from any thread.
unsafe impl Send for Callbacks {}
unsafe impl Sync for Callbacks {}

impl Callbacks {
    fn failed(what: &str) -> std::io::Error {
        std::io::Error::other(format!("the VFS failed to {what}"))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The store of an ORE opened through [`smelt_open_io`], its files opened
/// by the ORE's `open_store`.
struct VfsStore {
    ore: Arc<Callbacks>,
    open_store:
        unsafe extern "C" fn(user: *mut c_void, name: *const c_char, file: *mut SmeltIo) -> i32,
}

impl StoreFiles for VfsStore {
    fn open(&self, name: &str) -> std::io::Result<Arc<dyn Source>> {
        let cname = CString::new(name).map_err(std::io::Error::other)?;
        let mut file = SmeltIo {
            user: std::ptr::null_mut(),
            read: None,
            size: None,
            close: None,
            open_store: None,
        };
        let opened = {
            let _lock = self.ore.lock();
            unsafe { (self.open_store)(self.ore.io.user, cname.as_ptr(), &mut file) }
        };
        if opened != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("the VFS has no store file {name}"),
            ));
        }
        // Built after the lock above is released: dropping it on the way
        // out takes the lock again to call its close
        let file = Callbacks {
            io: SmeltIo {
                open_store: None,
                ..file
            },
            lock: self.ore.lock.clone(),
            _ore: Some(self.ore.clone()),
        };
        if file.io.read.is_none() || file.io.size.is_none() {
            return Err(std::io::Error::other(format!(
                "the VFS opened the store file {name} without a read or size callback"
            )));
        }
        Ok(Arc::new(file))
    }
}

impl Source for Callbacks {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        let read = self.io.read.ok_or_else(|| Self::failed("read"))?;
        let _lock = self.lock();
        let n = unsafe { read(self.io.user, offset, buf.as_mut_ptr(), buf.len()) };
        usize::try_from(n)
            .ok()
            .filter(|&n| n <= buf.len())
            .ok_or_else(|| Self::failed("read"))
    }

    fn size(&self) -> std::io::Result<u64> {
        let size = self.io.size.ok_or_else(|| Self::failed("give the size"))?;
        let _lock = self.lock();
        u64::try_from(unsafe { size(self.io.user) }).map_err(|_| Self::failed("give the size"))
    }
}

impl Drop for Callbacks {
    fn drop(&mut self) {
        if let Some(close) = self.io.close {
            let _lock = self.lock();
            unsafe { close(self.io.user) };
        }
    }
}

/// A sector's frame from 00:00:00, and the 10 bytes of Q its SBI gives it.
type Replacement = (u64, [u8; 10]);

type Tree = std::result::Result<Vec<TreeEntry>, (SmeltErr, String)>;

/// An open ORE.
pub struct Ingot {
    reader: Reader,
    /// A CD's tracks, none for what is not one.
    tracks: Vec<Track>,
    /// Its SBI's replacements by frame, in order, or why it has none.
    subq: std::result::Result<Vec<Replacement>, (SmeltErr, String)>,
    /// A title's or a set's files: each its name, and where it starts and
    /// how long it is in the byte view; none for what is neither.
    files: Vec<(CString, u64, u64)>,
    /// Share a listing between clones. An image-only caller never loads
    /// the optional index.
    tree: Arc<OnceLock<Tree>>,
}

fn paths(entries: Result<Vec<TreeEntry>, Error>) -> Tree {
    entries
        .and_then(|tree| {
            if tree.iter().any(|entry| entry.path.as_bytes().contains(&0)) {
                return Err(Error::Corrupt("a path holding a NUL".into()));
            }
            Ok(tree)
        })
        .map_err(|error| (code(&error), error.to_string()))
}

fn tree_for<'a>(tree: &'a OnceLock<Tree>, reader: &Reader) -> &'a Tree {
    tree.get_or_init(|| paths(reader.indexed_tree().map(Option::unwrap_or_default)))
}

impl Ingot {
    fn new(reader: Reader) -> std::result::Result<Self, Error> {
        let tracks = reader.tracks()?;
        let files = reader
            .files()?
            .into_iter()
            .map(|(name, start, len)| {
                CString::new(name)
                    .map(|name| (name, start, len))
                    .map_err(|_| Error::Corrupt("a file name holding a NUL".into()))
            })
            .collect::<std::result::Result<_, _>>()?;
        let subq = reader
            .subchannel_q()
            .map(|mut entries| {
                entries.sort_unstable_by_key(|&(frame, _)| frame);
                entries
            })
            .map_err(|error| (code(&error), error.to_string()));
        let mut reader = reader;
        let tree = Arc::new(OnceLock::new());
        if !reader.has_file_index() {
            tree.get_or_init(|| paths(reader.tree()));
        }
        Ok(Self {
            reader,
            tracks,
            subq,
            files,
            tree,
        })
    }

    /// The track whose file holds the sector at `lba`, and that file's
    /// first LBA.
    fn track_at(&self, lba: u64) -> Option<(&Track, u64)> {
        self.tracks.iter().find_map(|track| {
            let first = track.frame.checked_sub(LEAD_IN)?;
            (first <= lba && lba < first + track.sectors).then_some((track, first))
        })
    }
}

/// LBA 0's frame from 00:00:00.
const LEAD_IN: u64 = 150;

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn fail(code: SmeltErr, message: impl Into<String>) -> SmeltErr {
    let message = CString::new(message.into().replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|last| *last.borrow_mut() = message);
    code
}

fn code(error: &Error) -> SmeltErr {
    match error {
        Error::Io(_) => SmeltErrIo,
        Error::BadMagic { .. } => SmeltErrNotOre,
        Error::Corrupt(_) => SmeltErrCorrupt,
        _ => SmeltErrUnsupported,
    }
}

fn fail_with(error: Error) -> SmeltErr {
    fail(code(&error), error.to_string())
}

/// Run `f`, a panic in it an error rather than unwinding into C.
fn guard(f: impl FnOnce() -> SmeltErr) -> SmeltErr {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| fail(SmeltErrPanic, "smelt panicked"))
}

/// Copy `bytes` to `buf`, of the capacity in `*len`, `*len` then the length
/// needed.
///
/// # Safety
///
/// `len` is valid, and `buf`, when not NULL, holds `*len` bytes.
unsafe fn give(bytes: &[u8], buf: *mut u8, len: *mut usize) -> SmeltErr {
    unsafe { give_bytes(bytes, false, buf, len) }
}

/// As `give`, optionally adding the C terminator in the caller's buffer
/// so the shared tree needs only one copy of each path.
///
/// # Safety
///
/// The same requirements as `give`.
unsafe fn give_bytes(bytes: &[u8], nul: bool, buf: *mut u8, len: *mut usize) -> SmeltErr {
    let needed = bytes.len() + usize::from(nul);
    let capacity = unsafe { *len };
    unsafe { *len = needed };
    if buf.is_null() || capacity < needed {
        return fail(
            SmeltErrBufferTooSmall,
            format!("{needed} bytes needed, {capacity} given"),
        );
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len()) };
    if nul {
        unsafe { *buf.add(bytes.len()) = 0 };
    }
    SmeltOk
}

/// This build's version, `major << 16 | minor << 8 | patch`.
#[unsafe(no_mangle)]
pub extern "C" fn smelt_version() -> u32 {
    let part = |s: &str| s.parse::<u32>().unwrap_or(0);
    part(env!("CARGO_PKG_VERSION_MAJOR")) << 16
        | part(env!("CARGO_PKG_VERSION_MINOR")) << 8
        | part(env!("CARGO_PKG_VERSION_PATCH"))
}

/// The calling thread's last error, as text, "" if none: valid until its
/// next call into smelt.
#[unsafe(no_mangle)]
pub extern "C" fn smelt_last_error() -> *const c_char {
    LAST_ERROR.with(|last| last.borrow().as_ptr())
}

/// Open the ORE at `path`, UTF-8, and if it is thin, the store its chunks
/// lie in, the nearest `.ore-store` up from its folder. `opts` is NULL
/// for the defaults or options this build knows.
///
/// # Safety
///
/// `path` is a NUL-terminated string, `opts` NULL or valid, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_open(
    path: *const c_char,
    opts: *const OpenOptions,
    out: *mut *mut Ingot,
) -> SmeltErr {
    guard(|| {
        if path.is_null() || out.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let (cache_bytes, read_ahead, precache, flags) = match unsafe { options(opts) } {
            Ok(options) => options,
            Err(error) => return error,
        };
        let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
            return fail(SmeltErrArgument, "a path not UTF-8");
        };
        let path = Path::new(path);
        let reader = match Reader::open_opts(path, cache_bytes as usize, read_ahead, precache != 0)
        {
            Ok(reader) => reader,
            // The ORE reads, but not the store it needs
            Err(Error::Io(error))
                if error.kind() == std::io::ErrorKind::NotFound
                    && Reader::inspect(path).is_ok_and(|ore| ore.store_uuid().is_some()) =>
            {
                return fail(SmeltErrMissingStore, error.to_string());
            }
            Err(error) => return fail_with(error),
        };
        unsafe { finish_open(reader, flags, out) }
    })
}

/// [`smelt_open`] reading through `io`, a frontend's own file access,
/// rather than a path. A thin ORE has no folder to find its store from
/// this way: `io->open_store` opens its store's files, and without it a
/// thin ORE fails with SMELT_ERR_MISSING_STORE, as with a store whose
/// index does not open or that is another one. Unless `io` is NULL,
/// `io->user` is smelt's from this call
/// on, whether the open succeeds or not: `io->close` is called once
/// nothing reads through it any more, which a read-ahead or precache
/// thread winding down may put after `smelt_close` returns.
///
/// # Safety
///
/// `io` valid, its callbacks callable with its `user` from any thread, one
/// at a time, until `close`; `opts` NULL or valid, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_open_io(
    io: *const SmeltIo,
    opts: *const OpenOptions,
    out: *mut *mut Ingot,
) -> SmeltErr {
    guard(|| {
        if io.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let io = unsafe { &*io };
        // Taken now, so every way out below closes it
        let ore = Arc::new(Callbacks {
            io: SmeltIo {
                user: io.user,
                read: io.read,
                size: io.size,
                close: io.close,
                open_store: io.open_store,
            },
            lock: Arc::new(Mutex::new(())),
            _ore: None,
        });
        if out.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        if io.read.is_none() || io.size.is_none() {
            return fail(SmeltErrArgument, "a NULL read or size callback");
        }
        let (cache_bytes, read_ahead, precache, flags) = match unsafe { options(opts) } {
            Ok(options) => options,
            Err(error) => return error,
        };
        let store = io.open_store.map(|open_store| {
            Arc::new(VfsStore {
                ore: ore.clone(),
                open_store,
            }) as Arc<dyn StoreFiles>
        });
        let reader = match Reader::open_source(
            ore,
            store,
            cache_bytes as usize,
            read_ahead,
            precache != 0,
        ) {
            Ok(reader) => reader,
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                return fail(SmeltErrMissingStore, error.to_string());
            }
            Err(error) => return fail_with(error),
        };
        unsafe { finish_open(reader, flags, out) }
    })
}

/// `opts` as `(cache_bytes, read_ahead, precache, flags)`, NULL the
/// defaults.
unsafe fn options(opts: *const OpenOptions) -> std::result::Result<(u32, u32, u32, u32), SmeltErr> {
    if opts.is_null() {
        return Ok((0, 0, 0, 0));
    }
    let opts = unsafe { &*opts };
    if opts.flags & !SMELT_OPEN_DECRYPTED != 0 {
        return Err(fail(SmeltErrArgument, "options this build does not know"));
    }
    Ok((opts.cache_bytes, opts.read_ahead, opts.precache, opts.flags))
}

unsafe fn finish_open(mut reader: Reader, flags: u32, out: *mut *mut Ingot) -> SmeltErr {
    reader.set_decrypted(flags & SMELT_OPEN_DECRYPTED != 0);
    match Ingot::new(reader) {
        Ok(ingot) => {
            unsafe { *out = Box::into_raw(Box::new(ingot)) };
            SmeltOk
        }
        Err(error) => fail_with(error),
    }
}

/// Another ingot over the same ORE, for another thread, sharing a thin
/// ORE's store index.
///
/// # Safety
///
/// `ingot` is an open ingot no other thread is using, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_clone(ingot: *const Ingot, out: *mut *mut Ingot) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, out.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        match ingot.reader.try_clone() {
            Ok(reader) => {
                let clone = Ingot {
                    reader,
                    tracks: ingot.tracks.clone(),
                    subq: ingot.subq.clone(),
                    files: ingot.files.clone(),
                    tree: ingot.tree.clone(),
                };
                unsafe { *out = Box::into_raw(Box::new(clone)) };
                SmeltOk
            }
            Err(error) => fail_with(error),
        }
    })
}

/// Close an ingot; NULL is ignored.
///
/// # Safety
///
/// `ingot` is NULL or an open ingot, not used after.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_close(ingot: *mut Ingot) {
    if !ingot.is_null() {
        drop(unsafe { Box::from_raw(ingot) });
    }
}

/// The size in bytes of what the ORE holds: a disc image's, a ROM's, or a
/// CD's tracks end to end.
///
/// # Safety
///
/// `ingot` is an open ingot, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_logical_size(ingot: *const Ingot, out: *mut u64) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, out.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        unsafe { *out = ingot.reader.size() };
        SmeltOk
    })
}

/// Poll the ingot's precache: `*done` groups brought in of `*total` it
/// set out to bring — the ingot's own and its store's together — and
/// `*running` 1 while the thread is still at it, 0 when the run is over
/// or died trying: `*done` is then all that ever came. An ingot opened
/// without a precache answers 0, 0, 0. A `smelt_clone`d ingot answers
/// for the run of the ingot it was cloned from; the run belongs to
/// that one, and closing it stops the run whatever a clone is still
/// polling.
///
/// # Safety
///
/// `ingot` is an open ingot, `done`, `total` and `running` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_precache_progress(
    ingot: *const Ingot,
    done: *mut u64,
    total: *mut u64,
    running: *mut i32,
) -> SmeltErr {
    guard(|| {
        let Some(ingot) = (unsafe { ingot.as_ref() }) else {
            return fail(SmeltErrArgument, "a NULL ingot");
        };
        if done.is_null() || total.is_null() || running.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let progress = ingot.reader.precache_progress();
        unsafe {
            *done = progress.map_or(0, |p| p.done);
            *total = progress.map_or(0, |p| p.total);
            *running = progress.map_or(0, |p| p.running as i32);
        }
        SmeltOk
    })
}

/// The platform the ORE was written as, NUL-terminated: `gamecube`, `ps2`,
/// `snes`, `amiga` and so on, as ore-rs names them.
///
/// # Safety
///
/// `ingot` is an open ingot, `len` valid, `buf` NULL or of `*len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_platform(
    ingot: *const Ingot,
    buf: *mut c_char,
    len: *mut usize,
) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, len.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        let Ok(platform) = CString::new(ingot.reader.platform()) else {
            return fail(SmeltErrCorrupt, "a platform holding a NUL");
        };
        unsafe { give(platform.as_bytes_with_nul(), buf.cast(), len) }
    })
}

/// The name of the file the ORE was written from, NUL-terminated: a
/// cartridge's ROM's or a floppy's image's, `Game (Disk 1).ipf` say, for an
/// emulator that picks its loader by extension. SMELT_ERR_UNSUPPORTED for a
/// disc, a CD, a title or a set of several ROMs, which name none: a set's
/// names are its files'.
///
/// # Safety
///
/// `ingot` is an open ingot, `len` valid, `buf` NULL or of `*len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_file_name(
    ingot: *const Ingot,
    buf: *mut c_char,
    len: *mut usize,
) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, len.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        let Some(name) = ingot.reader.file_name() else {
            return fail(
                SmeltErrUnsupported,
                "no file name: not a cartridge's ROM or a floppy's image",
            );
        };
        let Ok(name) = CString::new(name) else {
            return fail(SmeltErrCorrupt, "a file name holding a NUL");
        };
        unsafe { give(name.as_bytes_with_nul(), buf.cast(), len) }
    })
}

/// The hash `scheme` of what the ORE holds, as recorded when it was
/// written: `blake3-256`, `sha-1`, `md5` or `crc-32` of a disc image or a
/// ROM, `blake3-256` of a CD's tracks end to end. A claim, not checked here.
///
/// # Safety
///
/// `ingot` is an open ingot, `scheme` a NUL-terminated string, `len` valid,
/// `buf` NULL or of `*len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_identity(
    ingot: *const Ingot,
    scheme: *const c_char,
    buf: *mut u8,
    len: *mut usize,
) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false, false) =
            (unsafe { ingot.as_ref() }, scheme.is_null(), len.is_null())
        else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        let scheme = unsafe { CStr::from_ptr(scheme) }.to_bytes();
        let found = ingot
            .reader
            .identity()
            .find(|&(view, algo, _)| view == "logical" && algo.as_bytes() == scheme);
        match found {
            Some((_, _, value)) => unsafe { give(value, buf, len) },
            None => fail(
                SmeltErrUnsupported,
                format!(
                    "no {} recorded",
                    String::from_utf8_lossy(scheme).into_owned()
                ),
            ),
        }
    })
}

/// Read `len` bytes at `offset` of what the ORE holds into `dst`:
/// SMELT_ERR_RANGE past its end, before anything is written. On any other
/// error, `dst` may hold some of the bytes: discard it.
///
/// # Safety
///
/// `ingot` is an open ingot no other thread is using, `dst` of `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_read(
    ingot: *mut Ingot,
    offset: u64,
    dst: *mut u8,
    len: usize,
) -> SmeltErr {
    guard(|| {
        let Some(ingot) = (unsafe { ingot.as_mut() }) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        if len == 0 {
            return SmeltOk;
        }
        if dst.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let size = ingot.reader.size();
        if offset.checked_add(len as u64).is_none_or(|end| end > size) {
            return fail(
                SmeltErrRange,
                format!("{len} bytes at {offset}, past {size}"),
            );
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(dst, len) };
        match ingot.reader.read_at(offset, dst) {
            Ok(()) => SmeltOk,
            Err(error) => fail_with(error),
        }
    })
}

/// A CD's tracks: 0 for what is not a CD.
///
/// # Safety
///
/// `ingot` is an open ingot, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_track_count(ingot: *const Ingot, out: *mut usize) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, out.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        unsafe { *out = ingot.tracks.len() };
        SmeltOk
    })
}

/// The `i`th track, from 0, into `out`: SMELT_ERR_RANGE past the last.
///
/// # Safety
///
/// `ingot` is an open ingot, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_track_at(
    ingot: *const Ingot,
    i: usize,
    out: *mut SmeltTrack,
) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, out.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        let Some(track) = ingot.tracks.get(i) else {
            return fail(
                SmeltErrRange,
                format!("track {i} of {}", ingot.tracks.len()),
            );
        };
        let Some(first) = track.frame.checked_sub(LEAD_IN) else {
            return fail(
                SmeltErrCorrupt,
                format!("track {} before LBA 0", track.number),
            );
        };
        unsafe {
            *out = SmeltTrack {
                number: track.number,
                high_density: track.high_density.into(),
                control: track.flags
                    | if track.mode == TrackMode::Audio {
                        0
                    } else {
                        0x4
                    },
                mode: match track.mode {
                    TrackMode::Audio => SmeltTrackMode::SmeltTrackAudio,
                    TrackMode::Mode1 => SmeltTrackMode::SmeltTrackMode1,
                    TrackMode::Mode2 => SmeltTrackMode::SmeltTrackMode2,
                },
                lba: (first + track.index1) as u32,
                pregap: track.index1 as u32,
                sectors: track.sectors.saturating_sub(track.index1) as u32,
                offset: track.offset,
            }
        };
        SmeltOk
    })
}

/// Read `n` whole sectors of a CD from `lba` into `dst`, 2,352 bytes each,
/// across tracks: SMELT_ERR_RANGE for a sector no track's file holds, as a
/// pregap the dump leaves out, before anything is written;
/// SMELT_ERR_UNSUPPORTED for what is not a CD. On any other error, `dst`
/// may hold some of the sectors: discard it.
///
/// # Safety
///
/// `ingot` is an open ingot no other thread is using, `dst` of
/// `n * SMELT_SECTOR` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_read_sectors(
    ingot: *mut Ingot,
    lba: u32,
    n: u32,
    dst: *mut u8,
) -> SmeltErr {
    guard(|| {
        let Some(ingot) = (unsafe { ingot.as_mut() }) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        if ingot.tracks.is_empty() {
            return fail(SmeltErrUnsupported, "not a CD");
        }
        if n == 0 {
            return SmeltOk;
        }
        if dst.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let sector = SMELT_SECTOR as usize;
        let dst = unsafe { std::slice::from_raw_parts_mut(dst, n as usize * sector) };
        // Checked whole first, so a read past a track's end writes nothing
        let (mut at, end) = (u64::from(lba), u64::from(lba) + u64::from(n));
        let mut spans = Vec::new();
        while at < end {
            let Some((track, first)) = ingot.track_at(at) else {
                return fail(SmeltErrRange, format!("sector {at} is in no track's file"));
            };
            let count = end.min(first + track.sectors) - at;
            spans.push((track.offset + (at - first) * sector as u64, count));
            at += count;
        }
        let mut written = 0;
        for (offset, count) in spans {
            let len = count as usize * sector;
            if let Err(error) = ingot
                .reader
                .read_at(offset, &mut dst[written..written + len])
            {
                return fail_with(error);
            }
            written += len;
        }
        SmeltOk
    })
}

/// The Q subchannel of the sector at `lba`, its 10 bytes without their CRC,
/// into `q` with `*replaced` 1 when the CD's SBI replaces it, as libcrypt
/// protected discs have it; `*replaced` 0 and `q` untouched when the drive
/// should generate it from the sector's position, as for every other.
///
/// # Safety
///
/// `ingot` is an open ingot, `q` of 10 bytes, `replaced` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_subq_replacement(
    ingot: *const Ingot,
    lba: u32,
    q: *mut u8,
    replaced: *mut u8,
) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false, false) =
            (unsafe { ingot.as_ref() }, q.is_null(), replaced.is_null())
        else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        let entries = match &ingot.subq {
            Ok(entries) => entries,
            Err((code, error)) => return fail(*code, error.clone()),
        };
        let frame = u64::from(lba) + LEAD_IN;
        match entries.binary_search_by_key(&frame, |&(frame, _)| frame) {
            Ok(i) => unsafe {
                std::ptr::copy_nonoverlapping(entries[i].1.as_ptr(), q, 10);
                *replaced = 1;
            },
            Err(_) => unsafe { *replaced = 0 },
        }
        SmeltOk
    })
}

/// A Wii U eShop title's files but its ticket, or a set's, a game's disks
/// or a cartridge's chips, in the order its byte view holds them: 0 for
/// what is neither.
///
/// # Safety
///
/// `ingot` is an open ingot, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_file_count(ingot: *const Ingot, out: *mut usize) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, out.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        unsafe { *out = ingot.files.len() };
        SmeltOk
    })
}

/// The `i`th file of a title or a set, from 0: where it starts in the byte view
/// into `*offset` and its size in bytes into `*size`, then its name,
/// NUL-terminated, into `name`: SMELT_ERR_RANGE past the last. `*offset`
/// and `*size` are written even when `name` is too small.
///
/// # Safety
///
/// `ingot` is an open ingot, `name_len`, `offset` and `size` valid, `name`
/// NULL or of `*name_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_file_at(
    ingot: *const Ingot,
    i: usize,
    name: *mut c_char,
    name_len: *mut usize,
    offset: *mut u64,
    size: *mut u64,
) -> SmeltErr {
    guard(|| {
        let Some(ingot) = (unsafe { ingot.as_ref() }) else {
            return fail(SmeltErrArgument, "a NULL ingot");
        };
        if name_len.is_null() || offset.is_null() || size.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let Some((file, start, len)) = ingot.files.get(i) else {
            return fail(SmeltErrRange, format!("file {i} of {}", ingot.files.len()));
        };
        unsafe {
            *offset = *start;
            *size = *len;
            give(file.as_bytes_with_nul(), name.cast(), name_len)
        }
    })
}

/// A title's ticket, as its folder had it, its bytes into `buf`:
/// SMELT_ERR_UNSUPPORTED for a title written without one, or what is not
/// a title.
///
/// # Safety
///
/// `ingot` is an open ingot, `len` valid, `buf` NULL or of `*len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_ticket(
    ingot: *const Ingot,
    buf: *mut u8,
    len: *mut usize,
) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, len.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        match ingot.reader.ticket() {
            Some((_, bytes)) => unsafe { give(bytes, buf, len) },
            None => fail(
                SmeltErrUnsupported,
                "no ticket: not a title, or written without one",
            ),
        }
    })
}

/// The files and directories an emulator mounts, read with no key:
///
/// - An ORE's optional file index, including DS files, 3DS ExeFS and
///   RomFS, and decrypted Switch files under their NCA names. A damaged
///   index fails tree access, while the byte view remains available.
/// - Without an index, Switch OREs with stored plaintext NCA headers
///   expose ordinary decrypted sections under the NCA filename. Patched
///   RomFS sections that require a base title are absent.
/// - A Wii U title's own, decrypted, as an emulator mounts an unpacked
///   title: `code`, `content` and `meta` and what they hold, from the
///   contents of an eShop title, or a disc's game partition, that the ORE
///   stores decrypted. None for a title written without its ticket, which
///   an emulator reads from the byte view with its own keys instead.
/// - A PS Vita game card's, its game partition's: `app/<title ID>/`, the
///   game, and `license/`. A game the ORE stores decrypted reads decrypted,
///   without its PFS metadata, `sce_pfs`, as a decrypted game's folder; one
///   stored as the card holds it reads so, `sce_pfs` and all, for an
///   emulator to decrypt with the license it makes from the card's.
///
/// 0 for anything else.
///
/// # Safety
///
/// `ingot` is an open ingot, `out` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_tree_count(ingot: *const Ingot, out: *mut usize) -> SmeltErr {
    guard(|| {
        let (Some(ingot), false) = (unsafe { ingot.as_ref() }, out.is_null()) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        match tree_for(&ingot.tree, &ingot.reader) {
            Ok(tree) => {
                unsafe { *out = tree.len() };
                SmeltOk
            }
            Err((code, error)) => fail(*code, error.clone()),
        }
    })
}

/// The `i`th entry of the tree, from 0, a directory before what it holds:
/// its path from the tree's root, `/`-separated, NUL-terminated, into
/// `name`, as `code/app.xml`; its size in bytes into `*size`, 0 for a
/// directory; and into `*is_dir`, 1 for a directory, 0 for a file.
/// SMELT_ERR_RANGE past the last. `*size` and `*is_dir` are written even
/// when `name` is too small.
///
/// # Safety
///
/// `ingot` is an open ingot, `name_len`, `size` and `is_dir` valid, `name`
/// NULL or of `*name_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_tree_at(
    ingot: *const Ingot,
    i: usize,
    name: *mut c_char,
    name_len: *mut usize,
    size: *mut u64,
    is_dir: *mut u8,
) -> SmeltErr {
    guard(|| {
        let Some(ingot) = (unsafe { ingot.as_ref() }) else {
            return fail(SmeltErrArgument, "a NULL ingot");
        };
        if name_len.is_null() || size.is_null() || is_dir.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let tree = match tree_for(&ingot.tree, &ingot.reader) {
            Ok(tree) => tree,
            Err((code, error)) => return fail(*code, error.clone()),
        };
        let Some(entry) = tree.get(i) else {
            return fail(SmeltErrRange, format!("entry {i} of {}", tree.len()));
        };
        unsafe {
            *size = entry.size;
            *is_dir = u8::from(entry.dir);
            give_bytes(entry.path.as_bytes(), true, name.cast(), name_len)
        }
    })
}

/// Read `len` bytes of the tree's file `i` from `offset` into `dst`:
/// SMELT_ERR_RANGE past the file's end, SMELT_ERR_ARGUMENT for a
/// directory.
///
/// # Safety
///
/// `ingot` is an open ingot, `dst` NULL only when `len` is 0, else of
/// `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn smelt_tree_read(
    ingot: *mut Ingot,
    i: usize,
    offset: u64,
    dst: *mut u8,
    len: usize,
) -> SmeltErr {
    guard(|| {
        let Some(ingot) = (unsafe { ingot.as_mut() }) else {
            return fail(SmeltErrArgument, "a NULL argument");
        };
        // The tree and the reader borrowed apart, so no read copies its entry
        let Ingot { tree, reader, .. } = ingot;
        let entry = match tree_for(tree, reader) {
            Ok(tree) => match tree.get(i) {
                Some(entry) => entry,
                None => return fail(SmeltErrRange, format!("entry {i} of {}", tree.len())),
            },
            Err((code, error)) => return fail(*code, error.clone()),
        };
        if entry.dir {
            return fail(SmeltErrArgument, format!("{} is a directory", entry.path));
        }
        if offset
            .checked_add(len as u64)
            .is_none_or(|end| end > entry.size)
        {
            return fail(
                SmeltErrRange,
                format!(
                    "{len} bytes at {offset} of {}, past {}",
                    entry.path, entry.size
                ),
            );
        }
        if len == 0 {
            return SmeltOk;
        }
        if dst.is_null() {
            return fail(SmeltErrArgument, "a NULL argument");
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(dst, len) };
        match reader.read_tree(entry, offset, dst) {
            Ok(()) => SmeltOk,
            Err(error) => fail_with(error),
        }
    })
}
