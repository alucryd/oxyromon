//! Binary format readers/writers: NCA header, NCZ tables, PFS0/NSP, CNMT,
//! the RomFS and NACP of a control NCA, and an XCI's HFS0 partitions.

pub mod cnmt;
pub mod nacp;
pub mod ncz;
pub mod romfs;

pub(crate) use crate::switch::read_vec;
pub use crate::switch::{nca, pfs0, xci};
