//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::util::get_system_directory;

mod test_iso_complete;
mod test_iso_complete_game_subfolders;
mod test_iso_incomplete;
mod test_records_system;
mod test_updates_existing_playlist;
