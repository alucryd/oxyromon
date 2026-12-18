//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod matrix;
mod test_all_regions_from_db;
mod test_all_regions_from_matches;
mod test_annotation_known_absent_ranks_below_unknown;
mod test_annotation_survives_dat_rename;
mod test_in_place_merged_clone_stubs;
mod test_legacy_row_keeps_global_directory;
mod test_merged;
mod test_merged_clone_stubs;
mod test_merged_clone_stubs_unmerged_clone;
mod test_merged_sorts_split_clone_archive;
mod test_one_region_from_db;
mod test_one_region_from_matches;
mod test_per_system_rom_directory_inside;
mod test_per_system_rom_directory_outside;
mod test_search_term_title;
mod test_sort_1g1r_catch_all;
mod test_sort_1g1r_clone_lists;
mod test_sort_1g1r_disk_ores;
mod test_sort_1g1r_infer_clones_parent_clone;
mod test_sort_1g1r_infer_clones_titles;
mod test_sort_1g1r_playlist;
mod test_sort_1g1r_subfolders_alpha;
mod test_sort_1g1r_without_roms;
mod test_sort_archive_custom_extension;
mod test_sort_by_name;
mod test_sort_custom_extension;
mod test_sort_games_by_weight;
mod test_sort_move_failure_keeps_committed_moves;
mod test_sort_moves_patches_with_their_extension;
mod test_sort_two_romfiles_onto_one_path;
mod test_title;
mod test_trim_categories;
mod test_trim_ignored;
mod test_trim_languages_only;
