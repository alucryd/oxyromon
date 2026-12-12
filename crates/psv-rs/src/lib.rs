//! PlayStation Vita game cards, part of oxyROMon.
//!
//! A card dumps to its image, which its first sector bounds, in one of four
//! shapes: the image alone (`.img`); the whole card as a BlackFin dumper
//! writes it, its chip's record inside and what lies past the image after
//! it; or the image behind a 512-byte header, `PSV\0` as PSVgameSD writes it
//! or `VCI\0`. No-Intro's PSVgameSD DAT lists the image alone, its BlackFin
//! DAT the whole card.
//!
//! ```no_run
//! use std::path::Path;
//!
//! let image = psv_rs::Image::open(Path::new("Game.psv")).unwrap();
//! println!("{:?}", image.kind);
//! for file in psv_rs::files(Path::new("Game.psv")).unwrap() {
//!     println!("{} ({} bytes)", file.path, file.size);
//! }
//! ```

mod error;
// The card model, shared with ore-rs: the vita crate's source, copied in
#[allow(dead_code, unused_imports)]
#[path = "vita/lib.rs"]
mod vita;

pub use error::{Error, Result};
pub use vita::card;
pub use vita::exfat::File;

use std::fs;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The size of a PSV or VCI header.
pub const HEADER: usize = 512;

/// What a PSVgameSD dump starts with.
pub const PSV_MAGIC: &[u8; 4] = b"PSV\0";

/// What a VCI dump starts with.
pub const VCI_MAGIC: &[u8; 4] = b"VCI\0";

/// Bytes copied at once.
const CHUNK: usize = 1 << 20;

/// What a dump holds besides the card's image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The image alone.
    Img,
    /// The whole card, as a BlackFin dumper writes it.
    BlackFin,
    /// The image behind PSVgameSD's header.
    Psv,
    /// The image behind a VCI header.
    Vci,
}

/// A dump, as its first bytes describe it.
#[derive(Clone, Debug)]
pub struct Image {
    pub kind: Kind,
    /// The PSV or VCI header before the image.
    pub header: Option<[u8; HEADER]>,
    /// The card's header, its image's first sector.
    pub card: card::Header,
    /// Where the image starts in the dump.
    pub offset: u64,
    /// The dump's size.
    pub size: u64,
}

impl Image {
    /// Read what `path` is. A dump shorter than its image is corrupt.
    pub fn open(path: &Path) -> Result<Image> {
        let mut file = fs::File::open(path)?;
        let size = file.metadata()?.len();
        let mut first = [0u8; HEADER];
        file.read_exact(&mut first)
            .map_err(|e| too_short(e, size))?;
        let (header, offset) = if &first[..4] == PSV_MAGIC || &first[..4] == VCI_MAGIC {
            (Some(first), HEADER as u64)
        } else {
            (None, 0)
        };
        let mut sector = [0u8; HEADER];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut sector)
            .map_err(|e| too_short(e, size))?;
        if &sector[..card::MAGIC.len()] != card::MAGIC {
            return Err(Error::BadMagic {
                expected: "a PlayStation Vita card image".into(),
                found: format!("{:02x?}", &sector[..8]),
            });
        }
        let card = card::parse(&sector).map_err(Error::card)?;
        if offset + card.size > size {
            return Err(Error::Corrupt(format!(
                "a dump of {size} bytes holding an image of {}",
                card.size
            )));
        }
        let kind = match &header {
            Some(header) if &header[..4] == PSV_MAGIC => Kind::Psv,
            Some(_) => Kind::Vci,
            None => {
                let mut record = [0u8; 16];
                file.seek(SeekFrom::Start(card::BLACKFIN.0))?;
                file.read_exact(&mut record)?;
                if &record == card::BLACKFIN_MAGIC {
                    Kind::BlackFin
                } else {
                    Kind::Img
                }
            }
        };
        Ok(Image {
            kind,
            header,
            card,
            offset,
            size,
        })
    }

    /// What lies past the image in the dump, in bytes.
    pub fn footer(&self) -> u64 {
        self.size - self.offset - self.card.size
    }
}

/// A read of a dump's first sectors that failed: short, or for another reason.
fn too_short(error: std::io::Error, size: u64) -> Error {
    match error.kind() {
        std::io::ErrorKind::UnexpectedEof => Error::Corrupt(format!(
            "a dump of {size} bytes, too short for a card image"
        )),
        _ => Error::Io(error),
    }
}

/// Every file of the card's exFAT partitions, each extent from the start of
/// the dump. Paths are as on the partition, such as `app/PCSA00017/eboot.bin`,
/// under the partition's device, such as `grw0/`, when the card has more than
/// one.
pub fn files(input: &Path) -> Result<Vec<File>> {
    files_of(&Image::open(input)?, input)
}

/// The files of `image`, which `input` holds.
fn files_of(image: &Image, input: &Path) -> Result<Vec<File>> {
    let mut reader = BufReader::new(fs::File::open(input)?);
    let partitions: Vec<&card::Partition> = image.card.exfat_partitions().collect();
    let mut files = vec![];
    for (i, partition) in partitions.iter().enumerate() {
        let start = image.offset + partition.offset;
        let prefix = match (partitions.len(), partition.mount()) {
            (1, _) => String::new(),
            (_, Some(mount)) => format!("{mount}/"),
            (_, None) => format!("partition{i}/"),
        };
        for mut file in
            vita::exfat::files(&mut reader, start, partition.size).map_err(Error::card)?
        {
            file.path = format!("{prefix}{}", file.path);
            for extent in &mut file.extents {
                extent.0 += start;
            }
            files.push(file);
        }
    }
    Ok(files)
}

/// Where a write goes until it completes.
fn part(output: &Path) -> PathBuf {
    let mut part = output.as_os_str().to_os_string();
    part.push(".part");
    PathBuf::from(part)
}

/// Copy `length` bytes from `reader` at `offset` to `writer`.
fn copy(
    reader: &mut (impl Read + Seek),
    offset: u64,
    length: u64,
    writer: &mut impl Write,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    reader.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; CHUNK];
    let mut left = length;
    while left > 0 {
        let n = left.min(CHUNK as u64) as usize;
        reader.read_exact(&mut buf[..n])?;
        writer.write_all(&buf[..n])?;
        progress(n as u64);
        left -= n as u64;
    }
    Ok(())
}

/// Extract the card's files to the directory `output`, as [`files`] names
/// them, and return them.
///
/// Written as `<output>.part`, moved into place once complete: a failed run
/// leaves nothing behind, and an existing `output` fails it. `progress` is
/// called with the dump's bytes read, and with those it skips once done; the
/// calls add up to its size.
pub fn extract(input: &Path, output: &Path, progress: &mut dyn FnMut(u64)) -> Result<Vec<File>> {
    if output.exists() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} already exists", output.display()),
        )));
    }
    let image = Image::open(input)?;
    let files = files_of(&image, input)?;
    let part = part(output);
    if part.exists() {
        // a stale run's leftovers go, but never with the dump read from them
        if input.canonicalize()?.starts_with(part.canonicalize()?) {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{} is inside {}", input.display(), part.display()),
            )));
        }
        fs::remove_dir_all(&part)?;
    }
    let result = (|| -> Result<()> {
        fs::create_dir_all(&part)?;
        let mut reader = BufReader::new(fs::File::open(input)?);
        let mut read = 0u64;
        for file in &files {
            let path = part.join(&file.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut writer = BufWriter::new(fs::File::create(&path)?);
            for &(offset, length) in &file.extents {
                copy(&mut reader, offset, length, &mut writer, &mut |n| {
                    read += n;
                    progress(n);
                })?;
            }
            // past its valid data, a file reads as zeros
            std::io::copy(
                &mut std::io::repeat(0).take(file.size - file.valid),
                &mut writer,
            )?;
            writer.flush()?;
        }
        progress(image.size.saturating_sub(read));
        Ok(())
    })();
    match result {
        Ok(()) => {
            fs::rename(&part, output)?;
            Ok(files)
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&part);
            Err(e)
        }
    }
}

/// What [`to_img`] takes off a PSV or VCI dump, which [`from_img`] puts back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stripped {
    pub header: [u8; HEADER],
    /// What lies past the image, often nothing.
    pub footer: Vec<u8>,
}

/// Write the image of a PSV or VCI dump alone to `output`, as No-Intro's
/// PSVgameSD DAT lists it, and return what it took off.
///
/// Written as `<output>.part`, moved into place once complete. `progress` is
/// called with the dump's bytes read; the calls add up to its size.
pub fn to_img(input: &Path, output: &Path, progress: &mut dyn FnMut(u64)) -> Result<Stripped> {
    let image = Image::open(input)?;
    let Some(header) = image.header else {
        return Err(Error::Unsupported(format!(
            "a {:?} dump has no PSV or VCI header to take off",
            image.kind
        )));
    };
    let mut reader = BufReader::new(fs::File::open(input)?);
    let part = part(output);
    let result = (|| -> Result<Vec<u8>> {
        let mut writer = BufWriter::new(fs::File::create(&part)?);
        progress(image.offset);
        copy(
            &mut reader,
            image.offset,
            image.card.size,
            &mut writer,
            progress,
        )?;
        writer.flush()?;
        let mut footer = vec![0u8; image.footer() as usize];
        reader.seek(SeekFrom::Start(image.offset + image.card.size))?;
        reader.read_exact(&mut footer)?;
        progress(footer.len() as u64);
        Ok(footer)
    })();
    match result {
        Ok(footer) => {
            fs::rename(&part, output)?;
            Ok(Stripped { header, footer })
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Write a VCI dump as the PSVgameSD dump of the same card to `output`.
///
/// A PSV header holds hashes of the 64 card keys a VCI header holds: SHA-256
/// of them as its two keys, SHA-1 of their first half as its signature, and
/// SHA-256 of all it holds past its header. The keys do not survive: a PSV
/// dump makes no VCI one.
///
/// Written as `<output>.part`, moved into place once complete. `progress` is
/// called with the dump's bytes read; the calls add up to its size.
pub fn vci_to_psv(input: &Path, output: &Path, progress: &mut dyn FnMut(u64)) -> Result<()> {
    use sha1::Sha1;
    use sha2::{Digest, Sha256};

    let image = Image::open(input)?;
    let (Kind::Vci, Some(vci)) = (image.kind, image.header) else {
        return Err(Error::Unsupported(format!(
            "a {:?} dump is no VCI dump",
            image.kind
        )));
    };
    // the card's whole size, all the dump holds past its header: the image and
    // what follows it, which a PSV header gives and hashes alike
    let device = u32::from_le_bytes(vci[0x08..0x0c].try_into().unwrap()) as u64;
    if device != image.size - image.offset {
        return Err(Error::Corrupt(format!(
            "a VCI header of a {device}-byte card before {} bytes",
            image.size - image.offset
        )));
    }
    let keys = &vci[0x10..0x50];
    let mut header = [0u8; HEADER];
    header[..4].copy_from_slice(PSV_MAGIC);
    header[0x04..0x08].copy_from_slice(&1u32.to_le_bytes());
    header[0x0c..0x2c].copy_from_slice(&Sha256::digest(keys));
    header[0x2c..0x40].copy_from_slice(&Sha1::digest(&keys[..32]));
    header[0x60..0x68].copy_from_slice(&device.to_le_bytes());
    // the image starts one sector in
    header[0x68..0x70].copy_from_slice(&1u64.to_le_bytes());

    let mut reader = BufReader::new(fs::File::open(input)?);
    let part = part(output);
    let result = (|| -> Result<()> {
        let mut file = fs::File::create(&part)?;
        let mut writer = BufWriter::new(&mut file);
        writer.write_all(&header)?;
        progress(image.offset);
        // the data is hashed as it is copied, its hash written once known
        let mut hasher = Sha256::new();
        let mut hashing = HashWriter(&mut writer, &mut hasher);
        copy(&mut reader, image.offset, device, &mut hashing, progress)?;
        writer.flush()?;
        drop(writer);
        header[0x40..0x60].copy_from_slice(&hasher.finalize());
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header)?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(fs::rename(&part, output)?),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// A writer that hashes what it writes.
struct HashWriter<'a, W: Write>(&'a mut W, &'a mut sha2::Sha256);

impl<W: Write> Write for HashWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.0.write(buf)?;
        sha2::Digest::update(self.1, &buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Write the PSV or VCI dump `stripped` came from, its image `input`, to
/// `output`.
///
/// Written as `<output>.part`, moved into place once complete. `progress` is
/// called with the image's bytes read; the calls add up to its size.
pub fn from_img(
    input: &Path,
    stripped: &Stripped,
    output: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    let magic = &stripped.header[..4];
    if magic != PSV_MAGIC && magic != VCI_MAGIC {
        return Err(Error::BadMagic {
            expected: "a PSV or VCI header".into(),
            found: format!("{magic:02x?}"),
        });
    }
    let image = Image::open(input)?;
    if image.header.is_some() || image.footer() > 0 {
        return Err(Error::Unsupported(format!(
            "a {:?} dump is not an image alone",
            image.kind
        )));
    }
    let mut reader = BufReader::new(fs::File::open(input)?);
    let part = part(output);
    let result = (|| -> Result<()> {
        let mut writer = BufWriter::new(fs::File::create(&part)?);
        writer.write_all(&stripped.header)?;
        copy(&mut reader, 0, image.size, &mut writer, progress)?;
        writer.write_all(&stripped.footer)?;
        writer.flush()?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(fs::rename(&part, output)?),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}
