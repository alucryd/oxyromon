//! The synthetic discs and titles the format crates' tests are built on,
//! one copy for all of them: junk as Dolphin's documentation describes it,
//! hashes and encryption from scratch, and made-up keys, as no real disc
//! or key may ship.
//!
//! One feature per family, each a module of its own: the families name
//! helpers alike (`noise`, `COMMON_KEY`, `cbc_encrypt`) with shapes that
//! differ, so they must not meet. A crate enables the families its tests
//! use and builds nothing else.

#[cfg(feature = "ctr")]
pub mod ctr;
#[cfg(feature = "ctr")]
pub mod ctr_title;
#[cfg(feature = "gcwii")]
pub mod gcwii;
#[cfg(feature = "nds")]
pub mod nds;
#[cfg(feature = "nup")]
pub mod nup;
#[cfg(feature = "ps3")]
pub mod ps3;
#[cfg(feature = "switch")]
pub mod switch;
#[cfg(feature = "vita")]
pub mod vita;
#[cfg(feature = "wiiu")]
pub mod wiiu;
