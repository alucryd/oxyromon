//! `nsz-rs`: NSP <-> NSZ zstd compression, part of oxyROMon.
//!
//! NSZs it writes are interchangeable with those of
//! [nsz](https://github.com/nicoboss/nsz) by Nico Bosshard (built on NUT by
//! Blake Warner), which it began as a port of.

pub mod compress;
pub mod decompress;
pub mod describe;
pub mod format;
pub mod pipeline;
// The Switch specifics, shared with ore-rs: `src/switch` is a copy of the
// switch crate's source
#[allow(dead_code, unused_imports)]
#[path = "switch/lib.rs"]
mod switch;

pub use switch::{crypto, error, keys};

pub use error::{Error, Result};
