//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_ore_store_settings;
mod test_ore_store_settings_grouped;
mod test_write_lock;
