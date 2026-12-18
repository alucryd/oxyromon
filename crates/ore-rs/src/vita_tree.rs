// SPDX-License-Identifier: MIT OR Apache-2.0
//! A PS Vita game card's files, as its game partition's exFAT holds them:
//! `app/<title ID>/`, the game, and `license/`, its license, read from the
//! logical stream. When the ORE stores the game decrypted, which it does
//! for all of the game or none of it, its files read decrypted and its PFS
//! metadata, `sce_pfs`, is left out, so that the folder is a decrypted
//! game's, which an emulator runs with no key and no AES.

use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};

use crate::error::{Error, Result};
use crate::reader::Reader;
use crate::vita::{card, exfat};
use crate::wiiu_tree::{At, TreeEntry};

/// A PSV or VCI header's size.
const HEADER: usize = 512;

/// The card model's error: a card that is not one is corrupt.
fn card_error(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::InvalidData => Error::Corrupt(error.to_string()),
        _ => Error::Io(error),
    }
}

/// The logical stream as a file, for the card model.
struct View<'a> {
    reader: &'a mut Reader,
    at: u64,
}

impl Read for View<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let len = buf
            .len()
            .min(self.reader.size().saturating_sub(self.at) as usize);
        self.reader
            .read_at(self.at, &mut buf[..len])
            .map_err(io::Error::other)?;
        self.at += len as u64;
        Ok(len)
    }
}

impl Seek for View<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let at = match pos {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(delta) => self.reader.size().checked_add_signed(delta),
            SeekFrom::Current(delta) => self.at.checked_add_signed(delta),
        };
        self.at = at.ok_or_else(|| io::Error::other("a seek before the stream"))?;
        Ok(self.at)
    }
}

impl Reader {
    /// The files of the PS Vita game card's game partition, `gro0`, a
    /// directory before what it holds, in directory order: none for an ORE
    /// of anything else. A game stored decrypted reads decrypted, without
    /// its `sce_pfs`; one stored as the card holds it reads so, `sce_pfs`
    /// and all.
    pub fn vita_tree(&mut self) -> Result<Vec<TreeEntry>> {
        if self.platform() != "vita" || self.size() < (HEADER + card::MAGIC.len()) as u64 {
            return Ok(Vec::new());
        }
        let mut first = [0; HEADER + 32];
        self.read_at(0, &mut first)?;
        let offset = if first.starts_with(card::MAGIC) {
            0
        } else if (first.starts_with(b"PSV\0") || first.starts_with(b"VCI\0"))
            && first[HEADER..].starts_with(card::MAGIC)
        {
            HEADER as u64
        } else {
            return Ok(Vec::new());
        };
        let mut sector = [0; 512];
        self.read_at(offset, &mut sector)?;
        let header = card::parse(&sector).map_err(card_error)?;
        let Some(gro0) = header
            .exfat_partitions()
            .find(|partition| partition.code == card::GAME_RO)
            .cloned()
        else {
            return Ok(Vec::new());
        };
        let start = offset + gro0.offset;
        if start + gro0.size > self.size() {
            return Err(Error::Corrupt("game partition past the Vita dump".into()));
        }
        let files = exfat::files(
            &mut View {
                reader: self,
                at: 0,
            },
            start,
            gro0.size,
        )
        .map_err(card_error)?;
        // Older writers could decrypt only some files. Without the whole-game
        // marker, keep sce_pfs and reconstruct every file as the card held it.
        let decrypted = self.meta.media.vita_decrypted;

        let mut tree = Vec::new();
        let mut dirs = HashSet::new();
        for file in files {
            // the PFS's metadata, which a decrypted game has none of
            let mut parts = file.path.split('/');
            if decrypted
                && parts.next() == Some("app")
                && parts
                    .nth(1)
                    .is_some_and(|part| part.eq_ignore_ascii_case("sce_pfs"))
            {
                continue;
            }
            // shortcut: an empty directory has no file to be found by, and is
            // left out; walk the exFAT's directories if a game needs one
            for (at, _) in file.path.match_indices('/') {
                let dir = &file.path[..at];
                if dirs.insert(dir.to_owned()) {
                    tree.push(TreeEntry {
                        path: dir.to_owned(),
                        size: 0,
                        dir: true,
                        at: At::Dir,
                    });
                }
            }
            tree.push(TreeEntry {
                path: file.path,
                size: file.size,
                dir: false,
                at: At::Extents {
                    extents: file
                        .extents
                        .iter()
                        .map(|&(at, len)| (start + at, len))
                        .collect(),
                    valid: file.valid,
                },
            });
        }
        Ok(tree)
    }

    /// Read `buf` from `offset` into a card's file lying in `extents`, which
    /// hold its first `valid` bytes, zeros after, in the tree's view.
    pub(crate) fn read_extents(
        &mut self,
        extents: &[(u64, u64)],
        valid: u64,
        offset: u64,
        buf: &mut [u8],
    ) -> Result<()> {
        let decrypted = self.decrypted();
        self.set_decrypted(self.meta.media.vita_decrypted);
        let result = (|| {
            let mut at = offset;
            let mut buf = &mut buf[..];
            let mut base = 0;
            for &(start, len) in extents {
                if buf.is_empty() || at >= valid {
                    break;
                }
                let len = len.min(valid - base);
                if at < base + len {
                    let take = (base + len - at).min(buf.len() as u64) as usize;
                    self.read_at(start + at - base, &mut buf[..take])?;
                    buf = &mut buf[take..];
                    at += take as u64;
                }
                base += len;
            }
            // past what its clusters hold
            buf.fill(0);
            Ok(())
        })();
        self.set_decrypted(decrypted);
        result
    }
}
