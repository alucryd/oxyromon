//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_election_order_migration;
mod test_no_matching_system;
mod test_pragmas_on_every_connection;
mod test_rom_names_slash_migration;
mod test_romfiles_path_unique_migration;
mod test_romfiles_system_id_migration;
mod test_unsafe_names_deleted_on_upgrade;
