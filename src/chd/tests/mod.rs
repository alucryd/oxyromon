//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_hd;
mod test_ld;
mod test_multiple_tracks_chd_check_with_fewer_roms;
