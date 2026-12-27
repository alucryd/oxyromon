//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_already_rebuilt;
mod test_clone_file_named_as_its_parents;
mod test_emptied_archive_to_split;
mod test_full_non_merged_to_non_merged;
mod test_global_relative_non_merged_to_split;
mod test_global_relative_split_to_merged;
mod test_global_relative_split_to_non_merged;
mod test_merge_and_unmerge_same_crc_collision;
mod test_merge_finds_parent_in_1g1r;
mod test_merge_game_converges_and_rejects_conflict;
mod test_merge_skips_trashed_parent;
mod test_merged_loose_sibling_clones;
mod test_merged_loose_to_non_merged;
mod test_merged_to_non_merged;
mod test_merged_with_stubs_to_non_merged;
mod test_non_merged_to_merged;
mod test_non_merged_to_split;
mod test_nothing_to_do;
mod test_per_system_rom_directory;
mod test_rebuild_recovers_missing_rom_and_expands_loose_clone;
mod test_split_beside_another_systems_archive;
mod test_split_to_full_non_merged;
mod test_split_to_merged;
mod test_split_to_non_merged;
mod test_split_to_non_merged_missing;
mod test_unmerge_flat_adopted;
mod test_unmerge_flat_adopted_parent_without_roms;
mod test_unmoved_split_to_merged;
