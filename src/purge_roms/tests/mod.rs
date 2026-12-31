//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::test_support::TestEnv;
use sqlx::Connection;

/// A second connection to the database of `env`, as another run has.
async fn other_connection(env: &mut TestEnv) -> SqliteConnection {
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    SqliteConnection::connect(&database).await.unwrap()
}

mod test_database_locked;
mod test_enter_keeps_files;
mod test_foreign;
mod test_foreign_imported_meanwhile;
#[cfg(unix)]
mod test_foreign_link_after_its_target;
mod test_foreign_no_system_per_system_rom_directory;
mod test_foreign_per_system_rom_directory;
mod test_foreign_skips_outside_directories;
mod test_foreign_store;
mod test_foreign_store_unreadable_wua;
mod test_foreign_subfolder;
mod test_missing;
mod test_missing_alloy_input;
#[cfg(unix)]
mod test_missing_behind_a_broken_symlink;
mod test_missing_last_ore_of_a_store;
mod test_missing_moved_meanwhile;
mod test_missing_per_system_rom_directory;
mod test_missing_subfolder;
#[cfg(unix)]
mod test_missing_symlink_to_a_deleted_folder;
mod test_missing_unreachable_rom_directory;
mod test_missing_unreachable_system_rom_directory;
mod test_orphans;
mod test_orphans_game_subfolders;
mod test_orphans_linked_meanwhile;
mod test_orphans_per_system_rom_directory;
mod test_orphans_skip_trash;
mod test_orphans_subfolder;
mod test_review;
mod test_trashed;
mod test_trashed_moved_meanwhile;
mod test_trashed_rom_directory;
mod test_unused_update_partitions;
mod test_unused_update_partitions_per_system_rom_directory;
mod test_update_partition_used_meanwhile;
