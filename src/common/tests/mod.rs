//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_fallback_skips_another_rows_file;
mod test_legacy_rows;
mod test_matches_header_rules_case_insensitive;
mod test_matches_header_rules_exact;
mod test_matches_header_rules_multi_rule;
mod test_matches_header_rules_out_of_bounds_offset;
mod test_matches_header_rules_short_buffer;
mod test_matches_header_rules_zero_size_and_empty_rules;
mod test_path_archive_custom_extension;
mod test_path_archive_multiple_files;
mod test_path_archive_single_file;
mod test_path_chd_multiple_tracks;
mod test_path_chd_single_track;
mod test_path_cso;
mod test_path_custom_extension;
mod test_path_game_subfolders;
mod test_path_game_subfolders_arcade_archive;
mod test_path_game_subfolders_disc;
mod test_path_game_subfolders_multiple;
mod test_path_game_subfolders_system;
mod test_path_jbfolder_ore;
mod test_path_original;
mod test_path_playlist;
mod test_path_playlist_game_subfolders;
mod test_path_playlist_subfolder_alpha;
mod test_path_rvz;
mod test_path_subfolder_alpha_letter;
mod test_path_subfolder_alpha_other;
mod test_ps3_update_directory;
mod test_relink_skips_another_files_row;
mod test_same_relative_path_per_system;
mod test_select_games_exact;
mod test_select_games_overlapping_patterns;
mod test_system_directory_equal_to_global;
mod test_system_directory_wins;
