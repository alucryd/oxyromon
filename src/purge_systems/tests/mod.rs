//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_purge_systems;
mod test_purge_systems_arcade;
mod test_purge_systems_by_name;
mod test_purge_systems_detach_collision;
mod test_purge_systems_per_system_rom_directory_inside;
mod test_purge_systems_per_system_rom_directory_outside;
