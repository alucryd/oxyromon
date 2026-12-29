//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::test_support::{GameRoms, RecordingTerm, TestEnv, dir_entry_names, rom_hashes};
use std::collections::BTreeMap;

/// A library of games that each list one ROM, `1.rom`, of these bytes, its file
/// at this path in the system's folder: `(name, bytes, path)`.
async fn library(games: &[(&str, &str, &str)]) -> (TestEnv, RecordingTerm) {
    let mut env = TestEnv::new().await;
    let roms: Vec<[(&str, &[u8]); 1]> = games
        .iter()
        .map(|(_, bytes, _)| [("1.rom", bytes.as_bytes())])
        .collect();
    let dat: Vec<GameRoms> = games
        .iter()
        .zip(&roms)
        .map(|((name, ..), roms)| (*name, &roms[..]))
        .collect();
    env.import_games_dat("Test System", "20260101", &dat).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for (name, bytes, path) in games {
        let path = system_directory.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let game = find_games_by_system_id(&mut env.connection, system.id)
            .await
            .into_iter()
            .find(|game| game.name == *name)
            .unwrap();
        let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
        create_or_update_romfile(
            &mut env.connection,
            &env.progress_bar,
            &path,
            &[&roms[0]],
            Some(system.id),
        )
        .await
        .unwrap();
    }
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    (env, term)
}

/// Where each game's file is in the system's folder, having checked that it holds
/// that game's ROM.
async fn places(env: &mut TestEnv) -> BTreeMap<String, String> {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let mut places = BTreeMap::new();
    for rom in env.roms_with_romfiles(&system).await {
        let game = find_game_by_id(&mut env.connection, rom.game_id).await;
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = env.romfile_path(&romfile);
        let (_, crc, ..) = rom_hashes(&std::fs::read(&path).unwrap());
        assert_eq!(rom.crc, Some(crc), "{}'s ROM", game.name);
        let path = path.strip_prefix(&system_directory).unwrap();
        places.insert(game.name, path.to_str().unwrap().to_owned());
    }
    places
}

async fn assert_places(env: &mut TestEnv, expected: &[(&str, &str)]) {
    let expected: BTreeMap<String, String> = expected
        .iter()
        .map(|(name, path)| ((*name).to_owned(), (*path).to_owned()))
        .collect();
    assert_eq!(places(env).await, expected);
}

mod matrix;
mod test_all_regions_from_db;
mod test_all_regions_from_matches;
mod test_annotation_known_absent_ranks_below_unknown;
mod test_annotation_survives_dat_rename;
mod test_in_place_merged_clone_stubs;
mod test_invalid_region;
mod test_legacy_row_keeps_global_directory;
mod test_merged;
mod test_merged_clone_stubs;
mod test_merged_clone_stubs_unmerged_clone;
mod test_merged_sorts_split_clone_archive;
mod test_one_region_from_db;
mod test_one_region_from_matches;
mod test_per_system_rom_directory_inside;
mod test_per_system_rom_directory_outside;
#[cfg(feature = "server")]
mod test_review;
mod test_search_term_title;
mod test_sort_1g1r_catch_all;
mod test_sort_1g1r_cia;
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
mod test_sort_files_in_each_others_place;
mod test_sort_games_by_weight;
mod test_sort_move_failure_keeps_committed_moves;
mod test_sort_moves_patches_with_their_extension;
mod test_sort_onto_another_file;
mod test_sort_patched_rom_onto_another_file;
mod test_sort_playlist_onto_another_file;
mod test_sort_shared_file;
mod test_sort_skips_a_missing_delta;
mod test_sort_two_romfiles_onto_one_path;
mod test_title;
mod test_trim_categories;
mod test_trim_ignored;
mod test_trim_languages_only;
mod test_unknown_system;
