//! NUP (NX Package) containers: decrypted Nintendo Switch and Switch 2 dumps,
//! a base game, its updates and its add-ons in one file, as the NUP 1.0 draft
//! specifies them (<https://github.com/a55uka/nup/blob/HEAD/SPEC.md>).
//!
//! A reader: [`Nup::open`] validates the superblock, the table of contents and
//! every offset in it before handing out anything it read,
//! [`Nup::verify`] checks every file against its SHA-256, and [`Nup::extract`]
//! writes a package's tree to a folder.

mod error;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use error::corrupt;
pub use error::{Error, Result};

/// `NUP` and the major version this crate reads.
pub const MAGIC: &[u8; 4] = b"NUP\x01";
const TOC_MAGIC: &[u8; 4] = b"TOC\x01";
const SUPERBLOCK: u64 = 0x80;
const TOC_HEADER: u64 = 0x30;
const PACKAGE: u64 = 0x40;
const DIR: u64 = 0x18;
const FILE: u64 = 0x50;
const ALIGN: u64 = 16;
const NO_DIR: u32 = u32::MAX;
const STANDALONE_UPDATE: u8 = 0x01;
/// Deeper than any dump's tree, and short enough that walking one stays cheap.
const MAX_DEPTH: usize = 64;
/// Far above a dump's table of contents, a few MiB for 100,000 files, and
/// its meta blocks, kept in memory whole.
const MAX_TOC: u64 = 256 << 20;
const MAX_META: u64 = 64 << 20;
/// Longer than any file system takes a name, 255 bytes on most.
const MAX_NAME: usize = 1024;
/// What a container's files may add up to once decoded, far above any game
/// with its updates and DLC: what a crafted one may make extract write.
const MAX_CONTENT: u64 = 1 << 40;
/// Names Windows keeps for its devices, whatever their extension.
const DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// What a package holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The game itself.
    Base,
    /// An update to the base, a container may hold several.
    Update,
    /// Add-on content (DLC), with a title ID of its own.
    Addon,
    /// Reserved by the specification.
    AddonUpdate,
    /// Reserved by the specification, for system data.
    System,
}

impl Kind {
    fn from_byte(byte: u8) -> Result<Kind> {
        Ok(match byte {
            0 => Kind::Base,
            1 => Kind::Update,
            2 => Kind::Addon,
            3 => Kind::AddonUpdate,
            4 => Kind::System,
            _ => return Err(Error::Unsupported(format!("package kind {byte}"))),
        })
    }

    /// The specification's name for the kind.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Base => "base",
            Kind::Update => "update",
            Kind::Addon => "addon",
            Kind::AddonUpdate => "addon_update",
            Kind::System => "system",
        }
    }
}

/// A package's metadata, from the TLV records of its meta block. Application
/// metadata (names, display version, publisher) rides on the base package,
/// or on the first one of a container without a base.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// The title, in the default language.
    pub name: Option<String>,
    /// The title by BCP-47 language tag, lowercased.
    pub names: Vec<(String, String)>,
    /// The version as players see it, `1.2.3`.
    pub display_version: Option<String>,
    pub publisher: Option<String>,
    /// The `main` module's ModuleId.
    pub build_id: Option<[u8; 32]>,
}

/// One package: the base game, an update or an add-on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub title_id: u64,
    /// The NCM content version, opaque: [`Meta::display_version`] is the one to show.
    pub version: u32,
    pub kind: Kind,
    /// An update in a container without a base, which needs one elsewhere.
    pub standalone_update: bool,
    pub meta: Meta,
    /// The files in its tree.
    pub files: u64,
    /// The bytes its files take in the container, what [`Nup::extract`] reads.
    pub stored_size: u64,
    root: u32,
}

/// A node's path, its node IDs from the root down, and `Ok` a directory's
/// index or `Err` a file's.
type Node = (Vec<usize>, std::result::Result<usize, usize>);

struct Dir {
    name: Range<usize>,
    first: usize,
    count: usize,
}

struct Entry {
    name: Range<usize>,
    size: u64,
    offset: u64,
    stored: u64,
    sha256: [u8; 32],
    zstd: bool,
}

/// An open NUP container, validated.
pub struct Nup {
    file: File,
    size: u64,
    packages: Vec<Package>,
    dirs: Vec<Dir>,
    files: Vec<Entry>,
    children: Vec<u32>,
    pool: Vec<u8>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn zeros(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| b == 0)
}

fn text(bytes: &[u8], what: &str) -> Result<String> {
    String::from_utf8(bytes.to_vec()).or_else(|_| corrupt(format!("{what} is not UTF-8")))
}

/// Where a name lies in the TOC's string pool. Names are kept there, once,
/// rather than copied out per record: records may all name the whole pool.
fn pooled(pool: &[u8], offset: u32, length: u32) -> Result<Range<usize>> {
    let (offset, length) = (offset as usize, length as usize);
    let range = offset..offset.saturating_add(length);
    match pool.get(range.clone()) {
        Some(_) => Ok(range),
        None => corrupt("a name lies outside the string pool"),
    }
}

/// A name for a message, whatever its bytes.
fn label(pool: &[u8], name: &Range<usize>) -> String {
    String::from_utf8_lossy(&pool[name.clone()]).into_owned()
}

impl Nup {
    /// Open the container at `path` and validate it: the superblock, the
    /// SHA-256 of the table of contents before reading anything in it, every
    /// offset and size against the file and against each other, and every
    /// package's tree. Codecs, package kinds and flags this crate doesn't know
    /// are refused.
    pub fn open(path: &Path) -> Result<Nup> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();

        let Superblock {
            toc_offset,
            toc_size,
            toc_sha256,
            blob_offset,
            file_size,
            package_count,
        } = Superblock::read(&mut file, size)?;

        if toc_size > MAX_TOC {
            return Err(Error::Unsupported(format!(
                "table of contents of {toc_size} bytes"
            )));
        }
        let mut toc = vec![0; toc_size as usize];
        file.seek(SeekFrom::Start(toc_offset))?;
        file.read_exact(&mut toc)?;
        if Sha256::digest(&toc).as_slice() != toc_sha256 {
            return corrupt("the table of contents doesn't match its SHA-256");
        }
        if &toc[..4] != TOC_MAGIC {
            return corrupt("bad table of contents magic");
        }
        if u32_at(&toc, 0x04) != package_count {
            return corrupt("the superblock and the table of contents count different packages");
        }
        let dir_count = u64_at(&toc, 0x08);
        let file_count = u64_at(&toc, 0x10);
        let pool_offset = u64_at(&toc, 0x18);
        let pool_size = u64_at(&toc, 0x20);
        let records = (package_count as u64)
            .checked_mul(PACKAGE)
            .zip(dir_count.checked_mul(DIR))
            .zip(file_count.checked_mul(FILE))
            .and_then(|((p, d), f)| TOC_HEADER.checked_add(p)?.checked_add(d)?.checked_add(f))
            .filter(|&end| end <= pool_offset)
            .filter(|_| {
                pool_offset
                    .checked_add(pool_size)
                    .is_some_and(|end| end <= toc_size)
            });
        let Some(records_end) = records else {
            return corrupt("the records and the string pool lie outside the table of contents");
        };
        if !(pool_offset - records_end).is_multiple_of(4) {
            return corrupt("the children array isn't a whole number of slots");
        }
        let pool = &toc[pool_offset as usize..(pool_offset + pool_size) as usize];

        let mut at = TOC_HEADER as usize;
        let mut packages = Vec::with_capacity(package_count as usize);
        let mut metas = Vec::with_capacity(package_count as usize);
        for index in 0..package_count {
            let record = &toc[at..at + PACKAGE as usize];
            at += PACKAGE as usize;
            let (package, meta) =
                read_package(record, index, dir_count, toc_offset + toc_size, file_size)?;
            packages.push(package);
            metas.push(meta);
        }

        let mut dirs = Vec::with_capacity(dir_count as usize);
        for _ in 0..dir_count {
            let record = &toc[at..at + DIR as usize];
            at += DIR as usize;
            dirs.push(Dir {
                name: pooled(pool, u32_at(record, 0x00), u32_at(record, 0x04))?,
                first: u32_at(record, 0x08) as usize,
                count: u32_at(record, 0x0C) as usize,
            });
        }

        let mut files = Vec::with_capacity(file_count as usize);
        for _ in 0..file_count {
            let record = &toc[at..at + FILE as usize];
            at += FILE as usize;
            files.push(read_file(record, pool, blob_offset, file_size)?);
        }

        let children: Vec<u32> = toc[records_end as usize..pool_offset as usize]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&slot| u32::from_le_bytes(slot))
            .collect();
        check_children(&dirs, &children, dir_count + file_count, pool)?;

        if files
            .iter()
            .try_fold(0u64, |total, entry| total.checked_add(entry.size))
            .is_none_or(|total| total > MAX_CONTENT)
        {
            return Err(Error::Unsupported(
                "files adding up to more than 1 TiB".into(),
            ));
        }

        check_extents(&files, &metas)?;
        check_bases(&packages)?;

        let mut nup = Nup {
            file,
            size,
            packages,
            dirs,
            files,
            children,
            pool: pool.to_vec(),
        };
        for index in 0..nup.packages.len() {
            let (files, stored_size) = nup
                .walk(nup.packages[index].root)?
                .iter()
                .filter_map(|(_, node)| node.err())
                .fold((0, 0), |(n, size), entry| {
                    (n + 1, size + nup.files[entry].stored)
                });
            let (offset, size) = metas[index];
            let meta = nup.meta(offset, size)?;
            let package = &mut nup.packages[index];
            (package.files, package.stored_size, package.meta) = (files, stored_size, meta);
        }
        Ok(nup)
    }

    /// The packages, in the order the container lists them.
    pub fn packages(&self) -> &[Package] {
        &self.packages
    }

    /// The container's size in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Every node under the directory `root`, depth first, each with its path
    /// relative to `root`. A directory reached twice is a cycle, or a tree
    /// that isn't one, and one past [`MAX_DEPTH`] refused.
    fn walk(&self, root: u32) -> Result<Vec<Node>> {
        let mut nodes = vec![];
        let mut seen = HashSet::from([root as usize]);
        let mut stack = vec![(root as usize, vec![])];
        while let Some((dir, path)) = stack.pop() {
            let dir = &self.dirs[dir];
            for &node in &self.children[dir.first..dir.first + dir.count] {
                let node = node as usize;
                let mut child = path.clone();
                if node < self.dirs.len() {
                    if !seen.insert(node) {
                        return corrupt(format!(
                            "directory \"{}\" is reached twice",
                            label(&self.pool, &self.dirs[node].name)
                        ));
                    }
                    child.push(node);
                    if child.len() > MAX_DEPTH {
                        return corrupt(format!("a tree is deeper than {MAX_DEPTH} directories"));
                    }
                    stack.push((node, child.clone()));
                    nodes.push((child, Ok(node)));
                } else {
                    child.push(node);
                    nodes.push((child, Err(node - self.dirs.len())));
                }
            }
        }
        Ok(nodes)
    }

    /// A meta block's records. The reference packer wrote every type one too
    /// low from 2026-11-04 (a55uka/nup#35); its blocks tell themselves apart
    /// by a type 0, which the specification never assigns, or by a type 7,
    /// the build ID, that isn't 32 bytes, which is where its source dump name
    /// went, a record it always writes.
    fn meta(&self, offset: u64, size: u64) -> Result<Meta> {
        let mut meta = Meta::default();
        if size == 0 {
            return Ok(meta);
        }
        if size > MAX_META {
            return Err(Error::Unsupported(format!("meta block of {size} bytes")));
        }
        let mut block = vec![0; size as usize];
        At::new(&self.file, offset, size).read_exact(&mut block)?;
        let mut records = vec![];
        let mut at = 0;
        while at + 8 <= block.len() {
            let kind = u16_at(&block, at);
            let length = u32_at(&block, at + 4) as usize;
            let Some(payload) = block.get(at + 8..(at + 8).saturating_add(length)) else {
                return corrupt("a meta record runs past its block");
            };
            records.push((kind, payload));
            at += 8 + length;
        }
        let shifted = records
            .iter()
            .any(|&(kind, payload)| kind == 0 || (kind == 7 && payload.len() != 32));
        for (kind, payload) in records {
            let kind = if shifted && kind <= 9 { kind + 1 } else { kind };
            match kind {
                0x0004 => meta.display_version = Some(text(payload, "the display version")?),
                0x0005 => meta.name = Some(text(payload, "the title")?),
                0x0006 => meta.publisher = Some(text(payload, "the publisher")?),
                0x0007 => {
                    meta.build_id = Some(
                        payload
                            .try_into()
                            .or_else(|_| corrupt("the build ID isn't 32 bytes"))?,
                    )
                }
                0x0009 => meta.names = localized(payload)?,
                // NPDM, NACP, icons, provenance and unknown types
                _ => {}
            }
        }
        Ok(meta)
    }

    /// Check every file against its SHA-256, reading each extent once.
    /// `progress` is called with the container bytes read, adding up to its
    /// size.
    pub fn verify(&self, progress: &mut dyn FnMut(u64)) -> Result<()> {
        let mut checked: HashMap<(u64, u64, bool), ([u8; 32], u64)> = HashMap::new();
        let mut read = 0;
        for entry in &self.files {
            match checked.get(&(entry.offset, entry.stored, entry.zstd)) {
                Some(&(sha256, size)) if sha256 == entry.sha256 && size == entry.size => continue,
                Some(_) => {
                    return corrupt(format!(
                        "\"{}\" shares an extent with a file of another SHA-256 or size",
                        label(&self.pool, &entry.name)
                    ));
                }
                None => {}
            }
            self.decode(entry, &mut std::io::sink(), &mut |n| {
                read += n;
                progress(n)
            })?;
            checked.insert(
                (entry.offset, entry.stored, entry.zstd),
                (entry.sha256, entry.size),
            );
        }
        progress(self.size - read);
        Ok(())
    }

    /// Write the tree of the package at `index` of [`Nup::packages`] to the
    /// folder `output`, through `<output>.part`, checking every file against
    /// its SHA-256. Names are labels: one that isn't a plain file name fails
    /// the extraction. `progress` is called with the container bytes read,
    /// adding up to the package's [`Package::stored_size`].
    pub fn extract(
        &self,
        index: usize,
        output: &Path,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        let Some(package) = self.packages.get(index) else {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("no package {index}"),
            )));
        };
        let part = part(output);
        if part.exists() {
            std::fs::remove_dir_all(&part)?;
        }
        std::fs::create_dir_all(&part)?;
        let result = (|| {
            for (path, node) in self.walk(package.root)? {
                let mut at = part.clone();
                for &node in &path {
                    let name = match node.checked_sub(self.dirs.len()) {
                        Some(file) => &self.files[file].name,
                        None => &self.dirs[node].name,
                    };
                    // long names first: they would cost every check below
                    let plain = name.len() <= MAX_NAME
                        && std::str::from_utf8(&self.pool[name.clone()]).is_ok_and(plain_name);
                    if !plain {
                        return corrupt(format!(
                            "\"{}\" isn't a file name",
                            label(&self.pool, name)
                        ));
                    }
                    at.push(std::str::from_utf8(&self.pool[name.clone()]).unwrap());
                }
                match node {
                    Ok(_) => std::fs::create_dir(&at)?,
                    Err(file) => {
                        let mut writer = BufWriter::new(File::create_new(&at)?);
                        self.decode(&self.files[file], &mut writer, progress)?;
                        writer.flush()?;
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_dir_all(&part);
            return Err(error);
        }
        if output.is_dir() {
            std::fs::remove_dir_all(output)?;
        } else if output.exists() {
            std::fs::remove_file(output)?;
        }
        if let Err(error) = std::fs::rename(&part, output) {
            let _ = std::fs::remove_dir_all(&part);
            return Err(error.into());
        }
        Ok(())
    }

    /// Stream a file's content into `out`, checking its size and SHA-256.
    fn decode(
        &self,
        entry: &Entry,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        let extent = Counted {
            inner: At::new(&self.file, entry.offset, entry.stored),
            progress,
        };
        let mut content: Box<dyn Read> = if entry.zstd {
            Box::new(
                zstd::stream::read::Decoder::with_buffer(BufReader::with_capacity(
                    1 << 20,
                    extent,
                ))?
                .single_frame(),
            )
        } else {
            Box::new(BufReader::with_capacity(1 << 20, extent))
        };
        let mut hashed = Hashed {
            inner: out,
            hasher: Sha256::new(),
        };
        // one byte more than recorded tells a file that is too long
        let written = std::io::copy(
            &mut (&mut content).take(entry.size.saturating_add(1)),
            &mut hashed,
        )
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::Other | std::io::ErrorKind::InvalidData if entry.zstd => {
                Error::Corrupt(format!("\"{}\": {e}", label(&self.pool, &entry.name)))
            }
            _ => Error::Io(e),
        })?;
        if written != entry.size {
            return corrupt(format!(
                "\"{}\" holds {written} bytes, not {}",
                label(&self.pool, &entry.name),
                entry.size
            ));
        }
        if hashed.hasher.finalize().as_slice() != entry.sha256 {
            return corrupt(format!(
                "\"{}\" doesn't match its SHA-256",
                label(&self.pool, &entry.name)
            ));
        }
        Ok(())
    }
}

/// What the superblock says of the rest of the container.
struct Superblock {
    toc_offset: u64,
    toc_size: u64,
    toc_sha256: [u8; 32],
    blob_offset: u64,
    file_size: u64,
    package_count: u32,
}

impl Superblock {
    /// Read it from the start of `file` and check it against the file's `size`.
    fn read(file: &mut File, size: u64) -> Result<Superblock> {
        let mut superblock = vec![0; SUPERBLOCK.min(size) as usize];
        file.read_exact(&mut superblock)?;
        if superblock.len() < 4 || superblock[..3] != MAGIC[..3] {
            return Err(Error::BadMagic {
                expected: "NUP".into(),
                found: String::from_utf8_lossy(&superblock[..superblock.len().min(3)]).into(),
            });
        }
        if superblock[3] != MAGIC[3] {
            return Err(Error::Unsupported(format!(
                "NUP major version {}",
                superblock[3]
            )));
        }
        if superblock.len() < SUPERBLOCK as usize {
            return corrupt("truncated superblock");
        }
        let header_size = u16_at(&superblock, 0x04) as u64;
        let toc_offset = u64_at(&superblock, 0x08);
        let toc_size = u64_at(&superblock, 0x10);
        let toc_sha256 = superblock[0x18..0x38].try_into().unwrap();
        let blob_offset = u64_at(&superblock, 0x38);
        let file_size = u64_at(&superblock, 0x40);
        let package_count = u32_at(&superblock, 0x48);
        let flags = u32_at(&superblock, 0x4C);
        if header_size < SUPERBLOCK {
            return corrupt(format!("header size {header_size:#x}"));
        }
        if flags != 0 {
            return Err(Error::Unsupported(format!("container flags {flags:#x}")));
        }
        if !zeros(&superblock[0x60..0x80]) {
            return corrupt("reserved superblock bytes are set");
        }
        if file_size != size {
            return corrupt(format!("{file_size} bytes recorded, {size} found"));
        }
        let toc_end = toc_offset.checked_add(toc_size);
        if toc_offset != header_size
            || toc_size < TOC_HEADER
            || toc_end.is_none_or(|end| end > blob_offset)
            || !blob_offset.is_multiple_of(ALIGN)
            || blob_offset > file_size
        {
            return corrupt(
                "the table of contents and the blob region overlap or lie outside the file",
            );
        }
        if package_count == 0 {
            return corrupt("no package");
        }
        Ok(Superblock {
            toc_offset,
            toc_size,
            toc_sha256,
            blob_offset,
            file_size,
            package_count,
        })
    }
}

/// A package's record, with the offset and size of its meta block, which lies
/// between the table of contents and the end of the file.
fn read_package(
    record: &[u8],
    index: u32,
    dir_count: u64,
    toc_end: u64,
    file_size: u64,
) -> Result<(Package, (u64, u64))> {
    let kind = Kind::from_byte(record[0x18])?;
    let flags = record[0x19];
    if flags & !STANDALONE_UPDATE != 0 {
        return Err(Error::Unsupported(format!(
            "package {index} flags {flags:#x}"
        )));
    }
    if !zeros(&record[0x1A..0x20]) || !zeros(&record[0x2C..0x40]) {
        return corrupt(format!("reserved bytes of package {index} are set"));
    }
    let root = u32_at(record, 0x08);
    let dirs_in_range = [root, u32_at(record, 0x0C), u32_at(record, 0x10)]
        .iter()
        .enumerate()
        .all(|(i, &dir)| (dir as u64) < dir_count || (i > 0 && dir == NO_DIR));
    if !dirs_in_range {
        return corrupt(format!("package {index} names a missing directory"));
    }
    let meta_offset = u64_at(record, 0x20);
    let meta_size = u32_at(record, 0x28) as u64;
    if meta_size > 0
        && (meta_offset < toc_end
            || meta_offset
                .checked_add(meta_size)
                .is_none_or(|end| end > file_size))
    {
        return corrupt(format!(
            "the meta block of package {index} lies outside the file"
        ));
    }
    let package = Package {
        title_id: u64_at(record, 0x00),
        version: u32_at(record, 0x14),
        kind,
        standalone_update: flags & STANDALONE_UPDATE != 0,
        meta: Meta::default(),
        files: 0,
        stored_size: 0,
        root,
    };
    Ok((package, (meta_offset, meta_size)))
}

/// A file's record, its extent checked against the blob region.
fn read_file(record: &[u8], pool: &[u8], blob_offset: u64, file_size: u64) -> Result<Entry> {
    let name = pooled(pool, u32_at(record, 0x00), u32_at(record, 0x04))?;
    let entry = Entry {
        size: u64_at(record, 0x08),
        offset: u64_at(record, 0x10),
        stored: u64_at(record, 0x18),
        sha256: record[0x20..0x40].try_into().unwrap(),
        zstd: match record[0x40] {
            0 => false,
            1 => true,
            codec => {
                return Err(Error::Unsupported(format!(
                    "codec {codec} of \"{}\"",
                    label(pool, &name)
                )));
            }
        },
        name,
    };
    if record[0x41] != 0 {
        return Err(Error::Unsupported(format!(
            "codec flags of \"{}\"",
            label(pool, &entry.name)
        )));
    }
    let consistent = if entry.size == 0 {
        entry.offset == 0 && entry.stored == 0 && !entry.zstd
    } else {
        entry.stored > 0
            && (entry.zstd || entry.stored == entry.size)
            && entry.offset >= blob_offset
            && entry.offset.is_multiple_of(ALIGN)
            && entry
                .offset
                .checked_add(entry.stored)
                .is_some_and(|end| end <= file_size)
    };
    if !consistent {
        return corrupt(format!(
            "the extent of \"{}\" is out of place",
            label(pool, &entry.name)
        ));
    }
    Ok(entry)
}

/// Every child is one of the `node_count` nodes, and every slot a directory's.
fn check_children(dirs: &[Dir], children: &[u32], node_count: u64, pool: &[u8]) -> Result<()> {
    if children.iter().any(|&node| node as u64 >= node_count) {
        return corrupt("a directory lists a missing node");
    }
    let mut slots = 0usize;
    for dir in dirs {
        if dir
            .first
            .checked_add(dir.count)
            .is_none_or(|end| end > children.len())
        {
            return corrupt(format!(
                "the children of \"{}\" lie outside the array",
                label(pool, &dir.name)
            ));
        }
        slots += dir.count;
    }
    if slots != children.len() {
        return corrupt("the directories don't use every child slot");
    }
    Ok(())
}

/// Extents are distinct or shared whole (dedup) by files of one codec, and
/// meta blocks sit apart from them.
fn check_extents(files: &[Entry], metas: &[(u64, u64)]) -> Result<()> {
    let mut extents: Vec<(u64, u64, bool)> = files
        .iter()
        .filter(|entry| entry.size > 0)
        .map(|entry| (entry.offset, entry.offset + entry.stored, entry.zstd))
        .collect();
    extents.sort_unstable();
    extents.dedup();
    if extents.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return corrupt("two extents overlap");
    }
    for &(offset, size) in metas.iter().filter(|(_, size)| *size > 0) {
        let at = extents.partition_point(|&(_, end, _)| end <= offset);
        if extents
            .get(at)
            .is_some_and(|&(start, _, _)| start < offset + size)
        {
            return corrupt("a meta block overlaps an extent");
        }
    }
    Ok(())
}

/// At most one base, and an update without one is flagged standalone.
fn check_bases(packages: &[Package]) -> Result<()> {
    let bases = packages
        .iter()
        .filter(|package| package.kind == Kind::Base)
        .count();
    if bases > 1 {
        return corrupt("more than one base package");
    }
    let has_base = bases == 1;
    if packages
        .iter()
        .any(|package| package.kind == Kind::Update && !has_base && !package.standalone_update)
    {
        return corrupt("an update has no base and isn't flagged standalone");
    }
    Ok(())
}

/// A localized titles record: language tags and their titles.
fn localized(mut payload: &[u8]) -> Result<Vec<(String, String)>> {
    let mut names: Vec<(String, String)> = vec![];
    while let Some((&length, rest)) = payload.split_first() {
        let length = length as usize;
        let (Some(tag), Some(size)) = (rest.get(..length), rest.get(length..length + 4)) else {
            return corrupt("a localized title runs past its record");
        };
        let size = u32::from_le_bytes(size.try_into().unwrap()) as usize;
        let Some(name) = rest.get(length + 4..(length + 4).saturating_add(size)) else {
            return corrupt("a localized title runs past its record");
        };
        let tag = text(tag, "a language tag")?.to_lowercase();
        if tag.is_empty() || names.iter().any(|(other, _)| *other == tag) {
            return corrupt(format!("language tag \"{tag}\" is empty or repeated"));
        }
        names.push((tag, text(name, "a localized title")?));
        payload = &rest[length + 4 + size..];
    }
    Ok(names)
}

/// Whether `name` is one plain file name on every system: no separator, no
/// drive (`C:`), nothing Windows trims away to `.` or `..`, and no device.
fn plain_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    !name.contains(['/', '\\', '\0', ':'])
        && !name.trim_end_matches(['.', ' ']).is_empty()
        && !DEVICES
            .iter()
            .any(|device| stem.eq_ignore_ascii_case(device))
        && matches!(
            Path::new(name).components().collect::<Vec<_>>()[..],
            [std::path::Component::Normal(_)]
        )
}

/// A file's bytes from `offset`, `length` of them, read at their position
/// rather than through the file's cursor, which readers sharing the file
/// would move under each other.
struct At<'a> {
    file: &'a File,
    offset: u64,
    end: u64,
}

impl<'a> At<'a> {
    fn new(file: &'a File, offset: u64, length: u64) -> At<'a> {
        At {
            file,
            offset,
            end: offset + length,
        }
    }
}

impl Read for At<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // bounded in u64 first: a usize is 32 bits on some targets
        let length = (self.end - self.offset).min(buf.len() as u64) as usize;
        if length == 0 {
            return Ok(0);
        }
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(self.file, &mut buf[..length], self.offset)?;
        #[cfg(windows)]
        let n =
            std::os::windows::fs::FileExt::seek_read(self.file, &mut buf[..length], self.offset)?;
        self.offset += n as u64;
        Ok(n)
    }
}

/// `<output>.part`.
fn part(output: &Path) -> PathBuf {
    let mut part = output.as_os_str().to_owned();
    part.push(".part");
    PathBuf::from(part)
}

/// A reader reporting what it reads.
struct Counted<'a, R> {
    inner: R,
    progress: &'a mut dyn FnMut(u64),
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        (self.progress)(n as u64);
        Ok(n)
    }
}

/// A writer hashing what it writes.
struct Hashed<'a> {
    inner: &'a mut dyn Write,
    hasher: Sha256,
}

impl Write for Hashed<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
