//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

pub(crate) mod merged_fixture;
mod test_cia;
mod test_cia_already_imported;
mod test_cia_multi_version;
mod test_cia_multi_version_missing;
mod test_cia_multi_version_same_size;
mod test_cia_unknown;
mod test_cso;
mod test_gb_ore;
mod test_headered_prefer_format_converts_on_import;
mod test_identical_tracks_archive;
mod test_identical_tracks_chd;
mod test_identical_tracks_loose;
mod test_identical_tracks_loose_partial;
mod test_identical_tracks_ore;
mod test_identical_tracks_surplus;
mod test_in_place_backslash_member;
mod test_in_place_corrupt_zip;
mod test_in_place_duplicate_ambiguous_and_unknown_stem;
mod test_in_place_force_zero_match;
mod test_in_place_incomplete_and_retry;
mod test_in_place_merged;
mod test_in_place_per_system_same_path;
mod test_in_place_preconditions;
mod test_in_place_refuses_unsafe_members;
mod test_in_place_rejects_crc_only_match;
mod test_in_place_shared_clone_subfolder;
mod test_in_place_skips_non_zip_and_auto_convert;
mod test_in_place_skips_trash;
mod test_in_place_split_clone_override;
mod test_in_place_split_to_merged_in_one_run;
mod test_iso_chd;
mod test_mame;
mod test_mame_chd;
mod test_mame_mixed;
mod test_multiple_tracks_chd;
mod test_multiple_tracks_ore;
mod test_multiple_tracks_ore_dump_cue;
mod test_multiple_tracks_ore_onto_a_file;
#[cfg(unix)]
mod test_non_utf8_filename;
mod test_none_selected;
mod test_nus;
mod test_nus_dsi_multi_version_missing;
mod test_nus_dsi_multi_version_zip;
mod test_nus_dsi_multi_version_zip_per_system_rom_directory;
mod test_nus_missing_h3;
mod test_nus_move_failure_keeps_committed_moves;
mod test_nus_multi_version;
mod test_nus_multi_version_missing;
mod test_nus_multi_version_missing_ticket;
mod test_nus_multi_version_per_system_rom_directory;
mod test_nus_ore;
mod test_nus_ore_onto_a_file;
mod test_nus_unlisted_ticket;
mod test_ore;
mod test_ore_set;
mod test_ore_set_onto_a_file;
mod test_original;
mod test_original_delete;
mod test_original_headered;
mod test_original_shared;
mod test_original_trash;
mod test_per_system_rom_directory;
mod test_prefer_format;
mod test_records_system;
mod test_relink_global_relative_row;
mod test_relink_records_system;
mod test_relink_skips_another_files_row;
mod test_rvz;
mod test_rvz_as_is;
mod test_sevenzip_multiple_files_full_game;
mod test_sevenzip_multiple_files_headered_mixed_games;
mod test_sevenzip_multiple_files_mixed_games;
mod test_sevenzip_multiple_files_partial_game;
mod test_sevenzip_single_file;
mod test_sevenzip_single_file_headered;
mod test_single_track_chd;
mod test_skips_only_its_own_row;
mod test_skips_only_its_own_row_with_system;
mod test_unattended_first_closest;
mod test_unknown_system;
mod test_wua;
mod test_wux;
mod test_zip_single_file;
mod test_zip_single_file_extract;
mod test_zip_special_characters;
mod test_zso;

/// The CIA with its original TMD, and its sole content as a loose file.
/// Clear content zero in the presence bitmap after extracting its bytes.
async fn cia_with_separate_content(env: &crate::test_support::TestEnv) -> (PathBuf, PathBuf) {
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let content = cia::extract_files_from_cia(&env.progress_bar, &cia, &env.tmp_directory)
        .await
        .unwrap()
        .remove(0);
    let mut bytes = std::fs::read(&cia).unwrap();
    bytes[0x20] &= !0x80;
    std::fs::write(&cia, bytes).unwrap();
    (cia, content)
}
