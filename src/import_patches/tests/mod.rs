//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_alloy;
mod test_alloy_missing_input;
mod test_alloy_payload;
mod test_alloy_unknown_builder;
mod test_alloy_unpinned;
mod test_bps;
mod test_bps_by_rom_id;
mod test_bps_ips;
mod test_ips;
mod test_non_utf8_patch_name;
mod test_records_system;
mod test_xdelta;

pub use crate::alloy::tests::{alloy_env, recipe, sha1_hex, write_recipe};
