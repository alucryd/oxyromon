// SPDX-License-Identifier: MIT OR Apache-2.0
//! The PlayStation Vita game card as dumped, shared by psv-rs: the card's
//! image, its header and partitions, the regions where a dump keeps what is
//! unique to its card, and the exFAT file system of its game partition.
//!
//! Errors are `std::io`'s, `InvalidData` for an image or a file system that
//! is not one, so that each host keeps its own error type.

pub mod card;
pub mod exfat;
