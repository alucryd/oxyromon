// SPDX-License-Identifier: MIT OR Apache-2.0
//! Where a reader's bytes come from: a file, or a frontend's own reads.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::io;

/// The bytes of an ORE, read by position: a [`File`], or what a frontend
/// that reaches its files through a VFS of its own provides. A reader with
/// read-ahead or a precache reads it from threads of its own too.
pub trait Source: Send + Sync {
    /// Read into `buf` at `offset`, returning how many bytes came back:
    /// fewer than asked only at the end.
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize>;

    /// The size of the whole ORE.
    fn size(&self) -> std::io::Result<u64>;
}

impl Source for File {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        io::read_at(self, buf, offset)
    }

    fn size(&self) -> std::io::Result<u64> {
        Ok(self.metadata()?.len())
    }
}

/// Fill `buf` from `offset`, or fail at the end of the source.
pub fn read_exact_at(source: &dyn Source, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        match source.read_at(&mut buf[done..], offset + done as u64)? {
            0 => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "reached end of file early",
                ));
            }
            n => done += n,
        }
    }
    Ok(())
}

/// Where a store's files come from: its folder, or a frontend's own opens.
pub trait StoreFiles: Send + Sync {
    /// The store's file `name`: `store.index`, `store.index.copy` or a
    /// segment, `segment-000001.ores`; [`std::io::ErrorKind::NotFound`]
    /// when there is none.
    fn open(&self, name: &str) -> std::io::Result<Arc<dyn Source>>;

    /// The store's folder, when it has one: an index read from a path is
    /// checked once a process for each version of the file.
    fn folder(&self) -> Option<&Path> {
        None
    }
}

impl StoreFiles for PathBuf {
    fn open(&self, name: &str) -> std::io::Result<Arc<dyn Source>> {
        Ok(Arc::new(File::open(self.join(name))?))
    }

    fn folder(&self) -> Option<&Path> {
        Some(self)
    }
}
