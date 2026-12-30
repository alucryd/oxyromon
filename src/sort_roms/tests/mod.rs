//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::test_support::{
    GameRoms, RecordingTerm, TestEnv, dir_entry_names, rom_hashes, snapshot,
};
use std::collections::BTreeMap;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";
const USERS: &[u8] = b"mine";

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

/// Writes a ZIP of these ROMs at `path` in the system's folder, and links them to it.
async fn store_archive(env: &mut TestEnv, path: &str, roms: &[(&str, &[u8])]) {
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crate::test_support::write_zip(&path, roms, zip::CompressionMethod::Stored);
    let mut linked = vec![];
    for (name, _) in roms {
        linked.push(find_rom(env, name).await);
    }
    create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &path,
        &linked.iter().collect_vec(),
        Some(system.id),
    )
    .await
    .unwrap();
}

/// Writes a patch of this ROM at `path` in the system's folder, and its rows.
async fn store_patch(env: &mut TestEnv, path: &str, rom_name: &str) {
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(path);
    std::fs::write(&path, rom_name).unwrap();
    let romfile_id = CommonRomfile::from_path(&path)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Patch,
            Some(system.id),
        )
        .await
        .unwrap();
    let rom = find_rom(env, rom_name).await;
    create_patch(&mut env.connection, rom_name, 0, rom.id, romfile_id).await;
}

/// Imports an IPS patch that sets the first byte of the ROM to `byte`.
async fn import_patch(env: &mut TestEnv, game: &str, rom_name: &str, byte: u8) {
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let game = games.iter().find(|other| other.name == game).unwrap();
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    let rom = roms.iter().find(|rom| rom.name == rom_name).unwrap();
    let path = env.tmp_directory.join("patch.ips");
    std::fs::write(&path, [b"PATCH\0\0\0\0\x01", &[byte][..], b"EOF"].concat()).unwrap();
    let path = path.to_str().unwrap();
    env.run(&["import-patches", path, "--rom", &rom.id.to_string()])
        .await
        .unwrap();
}

/// The files in `directory`, by their path in it, with their contents.
fn files(directory: &Path) -> BTreeMap<String, Vec<u8>> {
    snapshot(directory)
        .into_iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| {
            let name = path.strip_prefix(directory).unwrap().to_str().unwrap();
            (name.to_owned(), std::fs::read(&path).unwrap())
        })
        .collect()
}

/// Alpha and Beta share a file, in `Trash` with Alpha's patch and its delta, and a file
/// of the user's is at the place of the one elected.
async fn library_in_trash() -> (TestEnv, PathBuf) {
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom"), (BETA, "a", "1.rom")]).await;
    import_patch(&mut env, ALPHA, "1.rom", b'b').await;
    sort(&mut env, &["-r", "JP"]).await;
    assert_files(&mut env, &["Trash/1.flux", "Trash/1.ips", "Trash/1.rom"]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    write_users(&directory.join("1G1R/1.rom"));
    (env, directory)
}

fn write_users(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, USERS).unwrap();
}

/// The row of this file in the trash.
async fn find_trashed(env: &mut TestEnv, name: &str) -> Romfile {
    let path = format!("Test System/Trash/{name}");
    let romfiles = find_romfiles_by_path(&mut env.connection, &path).await;
    romfiles.into_iter().next().unwrap()
}

/// Puts a recipe of the ROM and a file it needs in the trash.
async fn store_recipe(env: &mut TestEnv, directory: &Path) {
    store_patch(env, "Trash/1.toml", "1.rom").await;
    store_payload(env, directory, "a.bin").await;
}

/// Puts a file of that recipe in its folder in the trash.
async fn store_payload(env: &mut TestEnv, directory: &Path, name: &str) {
    let recipe = find_trashed(env, "1.toml").await;
    let path = directory.join("Trash/1").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"payload").unwrap();
    let payload = CommonRomfile::from_path(&path)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Patch,
            recipe.system_id,
        )
        .await
        .unwrap();
    update_romfile_parent(&mut env.connection, payload, Some(recipe.id)).await;
}

/// Sorts with these options, and returns what it printed.
async fn sort(env: &mut TestEnv, options: &[&str]) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[&["sort-roms", "-a", "-y"], options].concat())
        .await
        .unwrap();
    term.contents()
}

/// Checks which files the system's folder has, and that each row's is there.
async fn assert_files(env: &mut TestEnv, expected: &[&str]) {
    let system = env.system().await;
    let files = files(&env.system_directory(&system).await);
    assert_eq!(files.keys().collect_vec(), expected);
    for romfile in env.romfiles().await {
        assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
    }
}

/// The one ROM of this name.
async fn find_rom(env: &mut TestEnv, name: &str) -> Rom {
    let system = env.system().await;
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
        if let Some(rom) = roms.into_iter().find(|rom| rom.name == name) {
            return rom;
        }
    }
    panic!("no ROM \"{name}\"");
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

/// Gives the ROMs of these games a patch each, at these places, holding their names.
async fn add_patches(env: &mut TestEnv, patches: &[(&str, &str)]) -> Vec<i64> {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let mut romfile_ids = vec![];
    for (game, path) in patches {
        let path = system_directory.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, game).unwrap();
        let romfile_id = CommonRomfile::from_path(&path)
            .unwrap()
            .create(
                &mut env.connection,
                &env.progress_bar,
                RomfileType::Patch,
                Some(system.id),
            )
            .await
            .unwrap();
        let mut roms = env.roms_with_romfiles(&system).await;
        for rom in &mut roms {
            if find_game_by_id(&mut env.connection, rom.game_id).await.name == *game {
                create_patch(&mut env.connection, game, 0, rom.id, romfile_id).await;
            }
        }
        romfile_ids.push(romfile_id);
    }
    romfile_ids
}

/// Imports a DAT of `games`, and puts their files in the system's folder with
/// [`put_flat`]. Returns that folder.
async fn flat_library(env: &mut TestEnv, games: &[GameRoms<'_>]) -> PathBuf {
    env.import_games_dat("Test System", "20260101", games).await;
    put_flat(env, games).await
}

/// Puts the files of each of the `games` in the system's folder, one game after the
/// other: a file replaces the one of its name, and takes its row. Returns that folder.
async fn put_flat(env: &mut TestEnv, games: &[GameRoms<'_>]) -> PathBuf {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::create_dir_all(&system_directory).unwrap();
    let db_games = find_games_by_system_id(&mut env.connection, system.id).await;
    for (game_name, files) in games {
        let game = db_games
            .iter()
            .find(|game| game.name == *game_name)
            .unwrap();
        for rom in find_roms_by_game_id_no_parents(&mut env.connection, game.id).await {
            let (_, data) = files.iter().find(|(name, _)| *name == rom.name).unwrap();
            let path = system_directory.join(&rom.name);
            std::fs::write(&path, data).unwrap();
            create_or_update_romfile(
                &mut env.connection,
                &env.progress_bar,
                &path,
                &[&rom],
                Some(system.id),
            )
            .await
            .unwrap();
        }
    }
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    system_directory
}

/// Moves the file of `rom_name`, and its row, to `path` in the system's folder.
async fn misplace(env: &mut TestEnv, directory: &Path, rom_name: &str, path: &str) {
    let new_path = directory.join(path);
    std::fs::create_dir_all(new_path.parent().unwrap()).unwrap();
    std::fs::rename(directory.join(rom_name), &new_path).unwrap();
    let romfiles = env.romfiles().await;
    let romfile = romfiles
        .iter()
        .find(|romfile| romfile.path == format!("Test System/{rom_name}"))
        .unwrap();
    let stored_path = env.stored_path(&new_path);
    update_romfile(
        &mut env.connection,
        romfile.id,
        &stored_path,
        romfile.size as u64,
        romfile.system_id,
    )
    .await
    .unwrap();
}

/// Sorts the library, and checks that its files are `expected`, by their paths in
/// the system's folder, that each row's file is there, and that sorting again
/// changes nothing. Returns what the first run printed.
async fn sort_into(
    env: &mut TestEnv,
    system_directory: &Path,
    expected: &[(&str, &[u8])],
) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["sort-roms", "-a", "-y", "-w"]).await.unwrap();
    let output = term.contents();

    let expected: BTreeMap<String, Vec<u8>> = expected
        .iter()
        .map(|(name, data)| ((*name).to_owned(), data.to_vec()))
        .collect();
    assert_eq!(files(system_directory), expected, "{output}");
    for romfile in env.romfiles().await {
        assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
    }

    let rows = env.rows().await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(files(system_directory), expected);
    assert_eq!(env.rows().await, rows);
    output
}

/// Each ROM of `game_name` that has a file, with its path in the system's folder.
async fn rom_paths(env: &mut TestEnv, game_name: &str) -> Vec<(String, String)> {
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let game = games.iter().find(|game| game.name == game_name).unwrap();
    let mut paths = vec![];
    for rom in find_roms_with_romfile_by_game_id(&mut env.connection, game.id).await {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = romfile.path.split_once('/').unwrap().1.to_owned();
        paths.push((rom.name, path));
    }
    paths.sort();
    paths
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
mod test_preview;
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
mod test_sort_archive_of_a_kept_and_an_ignored_game;
mod test_sort_by_name;
mod test_sort_copies_of_a_shared_file;
mod test_sort_custom_extension;
mod test_sort_file_linked_by_another_run;
mod test_sort_files_in_each_others_place;
mod test_sort_games_by_weight;
mod test_sort_gdi_sets;
mod test_sort_keeps_a_file_moved_into_an_emptied_directory;
mod test_sort_move_failure_keeps_committed_moves;
mod test_sort_moves_patches_with_their_extension;
mod test_sort_onto_an_equal_file;
mod test_sort_onto_another_file;
mod test_sort_patch_of_a_shared_archive;
mod test_sort_patched_rom_onto_another_file;
mod test_sort_patches_of_a_rom_in_place;
mod test_sort_patches_of_an_archive;
mod test_sort_patches_out_of_the_trash;
mod test_sort_playlist_onto_another_file;
mod test_sort_removes_emptied_directories;
mod test_sort_shared_file;
mod test_sort_shared_file_wanted_in_several_places;
mod test_sort_skips_a_missing_delta;
mod test_sort_two_romfiles_onto_one_path;
mod test_title;
mod test_trim_categories;
mod test_trim_ignored;
mod test_trim_languages_only;
mod test_unknown_system;
