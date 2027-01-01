//! What a builder gives: the output image as ranges of its inputs and of the
//! recipe's files, and the bytes no input has. Written out from the inputs,
//! it is the image; a store can instead take the inputs' chunks again for
//! the ranges that line up with them.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Extent {
    /// `len` bytes at `offset` in input `input`'s image.
    Input { input: usize, offset: u64, len: u64 },
    /// `len` bytes at `offset` in the recipe's payload `file`.
    Payload { file: String, offset: u64, len: u64 },
    /// Bytes of the output's own: headers, metadata, hashes.
    Bytes(Vec<u8>),
    /// `len` times `byte`.
    Fill { byte: u8, len: u64 },
}

impl Extent {
    pub fn len(&self) -> u64 {
        match self {
            Extent::Input { len, .. } | Extent::Payload { len, .. } | Extent::Fill { len, .. } => {
                *len
            }
            Extent::Bytes(bytes) => bytes.len() as u64,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The output image, extent after extent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Layout {
    pub extents: Vec<Extent>,
}

impl Layout {
    pub fn len(&self) -> u64 {
        self.extents.iter().map(Extent::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Append `extent`, joined to the last when it continues it.
    pub fn push(&mut self, extent: Extent) {
        if extent.is_empty() {
            return;
        }
        match (self.extents.last_mut(), &extent) {
            (
                Some(Extent::Input {
                    input: a,
                    offset,
                    len,
                }),
                Extent::Input {
                    input: b,
                    offset: next,
                    len: more,
                },
            ) if a == b && *offset + *len == *next => *len += more,
            (Some(Extent::Fill { byte: a, len }), Extent::Fill { byte: b, len: more })
                if a == b =>
            {
                *len += more
            }
            (Some(Extent::Bytes(bytes)), Extent::Bytes(more)) => bytes.extend_from_slice(more),
            _ => self.extents.push(extent),
        }
    }

    /// `old` bytes at `offset` of input 0 with `writes` over them, by
    /// position, resized to `new`, zeros past the old end. Writes neither
    /// overlap nor pass the new end.
    pub(crate) fn overlay(offset: u64, old: u64, new: u64, writes: BTreeMap<u64, Layout>) -> Self {
        let mut layout = Self::default();
        let keep = |layout: &mut Self, from: u64, to: u64| {
            layout.push(Extent::Input {
                input: 0,
                offset: offset + from,
                len: to.min(old).saturating_sub(from),
            });
            layout.push(Extent::Fill {
                byte: 0,
                len: to.saturating_sub(from.max(old)),
            });
        };
        let mut at = 0;
        for (start, write) in writes {
            keep(&mut layout, at, start);
            at = start + write.len();
            layout.append(write);
        }
        keep(&mut layout, at, new);
        layout
    }

    pub fn append(&mut self, other: Layout) {
        for extent in other.extents {
            self.push(extent);
        }
    }
}

/// Bytes no input has, in an anonymous file read as one more input.
pub(crate) struct Scratch {
    pub(crate) file: File,
    input: usize,
    len: u64,
}

impl Scratch {
    /// Nothing yet in `file`, to be read as input `input`.
    pub(crate) fn new(file: File, input: usize) -> Self {
        Self {
            file,
            input,
            len: 0,
        }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<Extent> {
        // A reader sharing the file may have moved it
        self.file.seek(SeekFrom::Start(self.len))?;
        self.file.write_all(bytes)?;
        let extent = Extent::Input {
            input: self.input,
            offset: self.len,
            len: bytes.len() as u64,
        };
        self.len += bytes.len() as u64;
        Ok(extent)
    }
}

pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// The inputs' images, in the recipe's order, and its payload folder.
pub struct Sources<'a> {
    pub inputs: Vec<Box<dyn ReadSeek + 'a>>,
    pub payload: Option<PathBuf>,
}

/// What reads at a time.
const BUFFER: usize = 1 << 20;

impl Sources<'_> {
    /// The same sources, borrowed, for a reader that takes them whole.
    pub(crate) fn reborrow(&mut self) -> Sources<'_> {
        Sources {
            inputs: self
                .inputs
                .iter_mut()
                .map(|input| Box::new(input) as Box<dyn ReadSeek>)
                .collect(),
            payload: self.payload.clone(),
        }
    }

    /// `buf.len()` bytes at `offset` of input `input`.
    pub fn read_input(&mut self, input: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        let source = self
            .inputs
            .get_mut(input)
            .ok_or_else(|| Error::Recipe(format!("no input {input}")))?;
        source.seek(SeekFrom::Start(offset))?;
        source.read_exact(buf)?;
        Ok(())
    }

    pub(crate) fn payload_file(&self, file: &str) -> Result<File> {
        let dir = self
            .payload
            .as_ref()
            .ok_or_else(|| Error::Recipe(format!("\"{file}\": the recipe carries no files")))?;
        // recipes check their files' paths; a symlink in the folder could
        // still lead out of it
        let path = dir.join(file).canonicalize()?;
        if !path.starts_with(dir.canonicalize()?) {
            return Err(Error::Recipe(format!(
                "\"{file}\" leads out of the recipe's folder"
            )));
        }
        Ok(File::open(path)?)
    }

    /// Each extent's bytes in turn, at most `BUFFER` at a time.
    pub fn stream(
        &mut self,
        extents: &[Extent],
        mut each: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut buf = vec![
            0;
            extents
                .iter()
                .map(Extent::len)
                .max()
                .unwrap_or(0)
                .min(BUFFER as u64) as usize
        ];
        for extent in extents {
            match extent {
                Extent::Bytes(bytes) => each(bytes)?,
                Extent::Fill { byte, len } => {
                    let fill = vec![*byte; (*len).min(BUFFER as u64) as usize];
                    let mut left = *len;
                    while left > 0 {
                        let n = left.min(BUFFER as u64) as usize;
                        each(&fill[..n])?;
                        left -= n as u64;
                    }
                }
                Extent::Input { input, offset, len } => {
                    let mut at = 0;
                    while at < *len {
                        let n = (*len - at).min(BUFFER as u64) as usize;
                        self.read_input(*input, offset + at, &mut buf[..n])?;
                        each(&buf[..n])?;
                        at += n as u64;
                    }
                }
                Extent::Payload { file, offset, len } => {
                    let mut source = self.payload_file(file)?;
                    source.seek(SeekFrom::Start(*offset))?;
                    let mut at = 0;
                    while at < *len {
                        let n = (*len - at).min(BUFFER as u64) as usize;
                        source.read_exact(&mut buf[..n])?;
                        each(&buf[..n])?;
                        at += n as u64;
                    }
                }
            }
        }
        Ok(())
    }

    /// The length of the payload's `file`.
    pub fn payload_len(&self, file: &str) -> Result<u64> {
        Ok(self.payload_file(file)?.metadata()?.len())
    }
}

/// A layout read in place, from its sources, as the image it describes:
/// for a writer that takes any seekable reader, so that the image is never
/// written out. Only what is read is read, and nothing its size is held.
pub struct Image<'a> {
    layout: &'a Layout,
    /// Where each extent starts in the image.
    starts: Vec<u64>,
    sources: Sources<'a>,
    len: u64,
    at: u64,
}

impl<'a> Image<'a> {
    pub fn new(layout: &'a Layout, sources: Sources<'a>) -> Self {
        let starts = layout
            .extents
            .iter()
            .scan(0, |at, extent| {
                let start = *at;
                *at += extent.len();
                Some(start)
            })
            .collect();
        Self {
            layout,
            starts,
            sources,
            len: layout.len(),
            at: 0,
        }
    }

    /// Fill `buf` from `offset`, failing past the end of the image.
    pub fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
        if offset + buf.len() as u64 > self.len {
            return Err(Error::Io(std::io::ErrorKind::UnexpectedEof.into()));
        }
        let mut done = 0;
        while done < buf.len() {
            let at = offset + done as u64;
            let i = self.starts.partition_point(|&start| start <= at) - 1;
            let within = at - self.starts[i];
            let extent = &self.layout.extents[i];
            let n = ((extent.len() - within) as usize).min(buf.len() - done);
            let out = &mut buf[done..done + n];
            match extent {
                Extent::Bytes(bytes) => {
                    out.copy_from_slice(&bytes[within as usize..within as usize + n])
                }
                Extent::Fill { byte, .. } => out.fill(*byte),
                Extent::Input { input, offset, .. } => {
                    self.sources.read_input(*input, offset + within, out)?
                }
                Extent::Payload { file, offset, .. } => {
                    let mut source = self.sources.payload_file(file)?;
                    source.seek(SeekFrom::Start(offset + within))?;
                    source.read_exact(out)?;
                }
            }
            done += n;
        }
        Ok(())
    }
}

impl Read for Image<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (self.len.saturating_sub(self.at)).min(buf.len() as u64) as usize;
        // at or past the end, as a seek may leave it
        if n == 0 {
            return Ok(0);
        }
        self.read_at(self.at, &mut buf[..n])
            .map_err(std::io::Error::other)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Image<'_> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let at = match pos {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(delta) => self.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.at.checked_add_signed(delta),
        };
        self.at = at.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before the start")
        })?;
        Ok(self.at)
    }
}

/// The written image's size and hashes, as a DAT lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hashes {
    pub size: u64,
    pub crc32: String,
    pub sha1: String,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `<output>.part`, where `output` is written before it is renamed into
/// place.
pub fn part_path(output: &Path) -> PathBuf {
    let mut part = output.as_os_str().to_owned();
    part.push(".part");
    PathBuf::from(part)
}

/// The size and hashes of the image `layout` describes, `each` given its
/// bytes in turn.
pub(crate) fn hashes(
    layout: &Layout,
    sources: &mut Sources,
    mut each: impl FnMut(&[u8]) -> Result<()>,
) -> Result<Hashes> {
    let (mut crc, mut sha1) = (crc32fast::Hasher::new(), Sha1::new());
    sources.stream(&layout.extents, |bytes| {
        crc.update(bytes);
        sha1.update(bytes);
        each(bytes)
    })?;
    Ok(Hashes {
        size: layout.len(),
        crc32: format!("{:08x}", crc.finalize()),
        sha1: hex(&sha1.finalize()),
    })
}

/// Write `layout` to `output`, through `<output>.part`, `progress` called
/// with the bytes written since its last call, their sum the output's size.
/// `check` judges the hashes before the output is renamed into place, so
/// that output that fails it never replaces one already there. On failure,
/// nothing is left behind.
pub fn write(
    layout: &Layout,
    sources: &mut Sources,
    output: &Path,
    check: &dyn Fn(&Hashes) -> Result<()>,
    progress: &mut dyn FnMut(u64),
) -> Result<Hashes> {
    let part = part_path(output);
    // a stale part, or a link planted there, is removed, not followed
    match std::fs::remove_file(&part) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)?;
    let result = (|| {
        let mut file = std::io::BufWriter::new(file);
        let hashes = hashes(layout, sources, |bytes| {
            file.write_all(bytes)?;
            progress(bytes.len() as u64);
            Ok(())
        })?;
        file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        check(&hashes)?;
        std::fs::rename(&part, output)?;
        Ok(hashes)
    })();
    if result.is_err() {
        // ours: made by create_new above
        let _ = std::fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extents_that_continue_each_other_are_joined() {
        let mut layout = Layout::default();
        layout.push(Extent::Input {
            input: 0,
            offset: 0,
            len: 4,
        });
        layout.push(Extent::Input {
            input: 0,
            offset: 4,
            len: 4,
        });
        layout.push(Extent::Input {
            input: 1,
            offset: 8,
            len: 4,
        });
        layout.push(Extent::Fill { byte: 0, len: 0 });
        layout.push(Extent::Fill { byte: 0xFF, len: 2 });
        layout.push(Extent::Fill { byte: 0xFF, len: 2 });
        layout.push(Extent::Bytes(vec![1]));
        layout.push(Extent::Bytes(vec![2]));
        assert_eq!(
            layout.extents,
            [
                Extent::Input {
                    input: 0,
                    offset: 0,
                    len: 8
                },
                Extent::Input {
                    input: 1,
                    offset: 8,
                    len: 4
                },
                Extent::Fill { byte: 0xFF, len: 4 },
                Extent::Bytes(vec![1, 2]),
            ]
        );
        assert_eq!(layout.len(), 18);
    }

    #[test]
    fn a_layout_is_written_from_its_sources() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("p"), b"xyz").unwrap();
        let mut sources = Sources {
            inputs: vec![Box::new(std::io::Cursor::new(b"abcdef".to_vec()))],
            payload: Some(dir.path().to_path_buf()),
        };
        let layout = Layout {
            extents: vec![
                Extent::Input {
                    input: 0,
                    offset: 2,
                    len: 3,
                },
                Extent::Payload {
                    file: "p".into(),
                    offset: 1,
                    len: 2,
                },
                Extent::Bytes(b"!".to_vec()),
                Extent::Fill { byte: b'-', len: 2 },
            ],
        };
        let output = dir.path().join("out");
        let mut written = 0;
        let hashes = write(&layout, &mut sources, &output, &|_| Ok(()), &mut |n| {
            written += n
        })
        .unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"cdeyz!--");
        assert_eq!((hashes.size, written), (8, 8));
        assert!(!dir.path().join("out.part").exists());
    }

    #[test]
    fn an_image_reads_as_its_layout_writes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("p"), b"xyz").unwrap();
        let sources = || Sources {
            inputs: vec![Box::new(std::io::Cursor::new(b"abcdef".to_vec()))],
            payload: Some(dir.path().to_path_buf()),
        };
        let layout = Layout {
            extents: vec![
                Extent::Input {
                    input: 0,
                    offset: 2,
                    len: 3,
                },
                Extent::Payload {
                    file: "p".into(),
                    offset: 1,
                    len: 2,
                },
                Extent::Bytes(b"!".to_vec()),
                Extent::Fill { byte: b'-', len: 2 },
            ],
        };
        let output = dir.path().join("out");
        write(&layout, &mut sources(), &output, &|_| Ok(()), &mut |_| {}).unwrap();
        let written = std::fs::read(&output).unwrap();

        let mut image = Image::new(&layout, sources());
        let mut all = Vec::new();
        image.read_to_end(&mut all).unwrap();
        assert_eq!(all, written);
        // every range, across extents' edges, from any position
        for from in 0..written.len() {
            for to in from..=written.len() {
                let mut buf = vec![0; to - from];
                image.seek(SeekFrom::Start(from as u64)).unwrap();
                image.read_exact(&mut buf).unwrap();
                assert_eq!(buf, written[from..to]);
            }
        }
        assert_eq!(image.seek(SeekFrom::End(0)).unwrap(), 8);
        assert_eq!(image.read(&mut [0; 4]).unwrap(), 0);
        image.seek(SeekFrom::End(1)).unwrap();
        assert_eq!(image.read(&mut [0; 4]).unwrap(), 0);
        assert!(image.read_at(7, &mut [0; 2]).is_err());
    }

    fn one_byte() -> (Layout, Sources<'static>) {
        let layout = Layout {
            extents: vec![Extent::Bytes(b"new".to_vec())],
        };
        (
            layout,
            Sources {
                inputs: Vec::new(),
                payload: None,
            },
        )
    }

    #[test]
    fn output_that_fails_its_check_replaces_nothing_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out");
        std::fs::write(&output, b"good").unwrap();
        let (layout, mut sources) = one_byte();
        let refuse = |_: &Hashes| Err(Error::WrongSource("no".into()));
        assert!(write(&layout, &mut sources, &output, &refuse, &mut |_| {}).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"good");
        assert!(!part_path(&output).exists());
    }

    #[test]
    fn a_failed_rename_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        // a folder where the output goes
        let output = dir.path().join("out");
        std::fs::create_dir(&output).unwrap();
        std::fs::write(output.join("x"), b"x").unwrap();
        let (layout, mut sources) = one_byte();
        assert!(write(&layout, &mut sources, &output, &|_| Ok(()), &mut |_| {}).is_err());
        assert!(!part_path(&output).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_where_the_part_goes_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        let output = dir.path().join("out");
        std::os::unix::fs::symlink(&victim, part_path(&output)).unwrap();
        let (layout, mut sources) = one_byte();
        write(&layout, &mut sources, &output, &|_| Ok(()), &mut |_| {}).unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        assert_eq!(std::fs::read(&output).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn a_payload_symlink_does_not_lead_out_of_the_recipe_s_folder() {
        let dir = tempfile::tempdir().unwrap();
        let payload = dir.path().join("payload");
        std::fs::create_dir(&payload).unwrap();
        std::fs::write(dir.path().join("secret"), b"secret").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret"), payload.join("link")).unwrap();
        let sources = Sources {
            inputs: Vec::new(),
            payload: Some(payload),
        };
        assert!(matches!(sources.payload_len("link"), Err(Error::Recipe(_))));
    }
}
