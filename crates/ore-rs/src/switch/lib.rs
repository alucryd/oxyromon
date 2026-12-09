// SPDX-License-Identifier: MIT
//! The Nintendo Switch specifics shared by nsz-rs and ore-rs: `prod.keys`
//! and `title.keys` and the keys derived from them, the AES modes the
//! console uses, an NCA's header and sections, a ticket's title key, and
//! the PFS0 of an NSP and the HFS0 partitions of an XCI.
//!
//! Its `error::Error` is nsz-rs's `Error`, re-exported there.

use std::io::{self, Read};

pub mod crypto;
pub mod error;
pub mod keys;
pub mod nca;
pub mod pfs0;
pub mod ticket;
pub mod xci;

/// Read exactly `len` bytes. The buffer grows as data actually arrives, so a
/// bogus length from an untrusted header fails with `UnexpectedEof` instead of
/// attempting a huge up-front allocation.
pub fn read_vec<R: Read>(r: &mut R, len: u64) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    r.by_ref().take(len).read_to_end(&mut buf)?;
    if (buf.len() as u64) < len {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated data",
        ));
    }
    Ok(buf)
}
