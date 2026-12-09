//! Binary format readers/writers: NCA header, NCZ tables, PFS0/NSP, CNMT,
//! the RomFS and NACP of a control NCA, and an XCI's HFS0 partitions.

use std::io::{self, Read};

pub mod cnmt;
pub mod nacp;
pub mod nca;
pub mod ncz;
pub mod pfs0;
pub mod romfs;
pub mod xci;

/// Read exactly `len` bytes. The buffer grows as data actually arrives, so a
/// bogus length from an untrusted header fails with `UnexpectedEof` instead of
/// attempting a huge up-front allocation.
pub(crate) fn read_vec<R: Read>(r: &mut R, len: u64) -> io::Result<Vec<u8>> {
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
