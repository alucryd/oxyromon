// SPDX-License-Identifier: MIT OR Apache-2.0
//! The PlayStation 3 as Redump dumps it and the PlayStation Network serves
//! it, shared by ird-rs and ore-rs: discs of 2048-byte sectors, the regions
//! sector 0 lists left plain and the ones between them encrypted with the
//! disc key, an ISO 9660 file system with Joliet names; and PKGs, whose
//! data region is one AES-128-CTR stream under a constant key of the format
//! and the IV the header carries.
//!
//! Errors are `std::io`'s, `InvalidData` for a disc or package that is not
//! one, so that each host keeps its own error type.

pub mod disc;
pub mod pkg;
