//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod test_dat;
mod test_dat_arcade;
mod test_dat_as_is;
mod test_dat_backslash_names;
mod test_dat_categories;
mod test_dat_categories_updated;
mod test_dat_custom_name;
mod test_dat_custom_name_forced;
mod test_dat_custom_name_replaced;
mod test_dat_custom_name_revert;
mod test_dat_custom_name_updated;
mod test_dat_headered;
mod test_dat_headered_duplicate_clrmamepro;
mod test_dat_headered_embedded;
mod test_dat_headered_skipped_header;
mod test_dat_into_custom_adopted_by_official;
mod test_dat_into_custom_clone_survives_parent_removal;
mod test_dat_into_custom_renamed;
mod test_dat_into_custom_renamed_keeps_patches;
mod test_dat_into_custom_renamed_missing_parent;
mod test_dat_into_custom_replaced_by_official;
mod test_dat_into_custom_survives_update;
mod test_dat_into_name_clash_refused;
mod test_dat_into_official_not_renamed;
mod test_dat_mame;
mod test_dat_mame_chd;
mod test_dat_mame_listxml;
mod test_dat_mame_mixed;
mod test_dat_nus;
mod test_dat_outdated_forced;
mod test_dat_outdated_should_do_nothing;
mod test_dat_parent_clone;
mod test_dat_path_traversal;
mod test_dat_serials;
mod test_dat_updated;
mod test_dat_updated_orphan_archive;
mod test_dat_updated_orphan_archive_mismatch;
mod test_dat_updated_orphan_chd;
mod test_dat_updated_orphan_chd_mismatch;
mod test_dat_updated_renamed_arcade;
mod test_dat_updated_renamed_cue_bin;
mod test_dat_updated_renamed_cue_chd;
mod test_dat_updated_renamed_cue_identical_tracks;
mod test_dat_updated_renamed_cue_mismatch;
mod test_dat_updated_renamed_cue_same_game;
mod test_dat_updated_renamed_cue_shared_track;
mod test_dat_updated_renamed_disk_chd_place_taken;
#[cfg(unix)]
mod test_dat_updated_renamed_linked_disk_chd;
#[cfg(unix)]
mod test_dat_updated_renamed_linked_redump_chd;
#[cfg(unix)]
mod test_dat_updated_renamed_linked_rom;
mod test_dat_updated_renamed_onto_another_file;
mod test_dat_updated_renamed_subfolder;
mod test_dat_updated_trashed_subfolder;
mod test_dat_updated_undeletable_subfolder;
mod test_regions_france_germany;
mod test_regions_world;
mod test_rename_cue_files;
mod test_zip_nested;
mod test_zip_update_known_system;
mod test_zip_update_unknown_system;
