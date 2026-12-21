//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::test_support::{
    DatGame, RecordingTerm, SyntheticGdiGame, SyntheticGdiSpec, TestEnv, logiqx_dat, rom_hashes,
    synthetic_bytes, write_zip,
};
use std::collections::BTreeMap;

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
mod test_dat_updated_gdi_and_disk_chd;
mod test_dat_updated_gdi_archive_onto_blocked;
mod test_dat_updated_gdi_blocked_name_reused;
mod test_dat_updated_gdi_blocked_name_reused_chain;
mod test_dat_updated_gdi_cue_replaced;
mod test_dat_updated_gdi_name_reused;
mod test_dat_updated_gdi_renamed_chain;
mod test_dat_updated_gdi_swapped_games;
mod test_dat_updated_gdi_swapped_tracks;
mod test_dat_updated_gdi_taken_place;
mod test_dat_updated_gdi_traded_with_archive;
mod test_dat_updated_gdi_unmatched;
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
mod test_dat_updated_renamed_subfolder;
mod test_dat_updated_trashed_subfolder;
mod test_dat_updated_undeletable_subfolder;
mod test_regions_france_germany;
mod test_regions_world;
mod test_rename_cue_files;
mod test_zip_nested;
mod test_zip_update_known_system;
mod test_zip_update_unknown_system;

const GDI_SYSTEM: &str = "Sega - Dreamcast";

/// Writes a DAT at `version` of GDI sets, a game's name and its files' seed each: the same seed
/// gives the same files, all named alike whatever the game. Returns its path and the games.
fn write_gdi_dat(
    env: &TestEnv,
    version: &str,
    games: &[(&str, u8)],
) -> (PathBuf, Vec<SyntheticGdiGame>) {
    let specs: Vec<SyntheticGdiSpec> = games
        .iter()
        .map(|(game_name, seed)| SyntheticGdiSpec {
            game_name,
            companion_name: Some("IP.BIN"),
            seed: *seed,
            ..Default::default()
        })
        .collect();
    let set = env.create_synthetic_gdi_set(GDI_SYSTEM, &specs);
    let dat = std::fs::read_to_string(&set.dat_path).unwrap();
    std::fs::write(&set.dat_path, dat.replace("20261221", version)).unwrap();
    (set.dat_path, set.games)
}

/// An environment whose library holds the GDI sets `games`, as [`write_gdi_dat`] makes them,
/// and the system's directory.
async fn gdi_library(games: &[(&str, u8)]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let (dat_path, games) = write_gdi_dat(&env, "20260101", games);
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for game in &games {
        env.import_roms(&[&game.folder]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

type GameFiles = Vec<(&'static str, Vec<u8>)>;

/// The files of a GDI set, named alike whatever its `seed`, which gives their contents.
fn gdi_set(seed: u8) -> GameFiles {
    // the empty lines, which are ignored, make each set's sheet its own
    let sheet = format!(
        "3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track03.bin 0\n{}",
        "\n".repeat(seed.into())
    );
    vec![
        ("disc.gdi", sheet.into_bytes()),
        ("track01.bin", synthetic_bytes(700, seed, 1)),
        ("track02.raw", synthetic_bytes(700, seed, 2)),
        ("track03.bin", synthetic_bytes(700, seed, 3)),
    ]
}

/// The files of a game that is not a GDI set, its first named as a set's.
fn other_game(seed: u8) -> GameFiles {
    vec![
        ("track01.bin", synthetic_bytes(500, seed, 1)),
        ("extra.bin", synthetic_bytes(500, seed, 2)),
    ]
}

fn write_dat(env: &TestEnv, version: &str, games: &[(&str, &GameFiles)]) -> PathBuf {
    let files: Vec<_> = games.iter().map(|(_, files)| borrowed(files)).collect();
    let games: Vec<DatGame> = games
        .iter()
        .zip(&files)
        .map(|((game_name, _), files)| (*game_name, files.as_slice()))
        .collect();
    let dat = logiqx_dat(GDI_SYSTEM, &games).replace("20261221", version);
    let dat_path = env.tmp_directory.join(format!("{version}.dat"));
    std::fs::write(&dat_path, dat).unwrap();
    dat_path
}

fn borrowed(files: &GameFiles) -> Vec<(&str, &[u8])> {
    files
        .iter()
        .map(|(name, bytes)| (*name, bytes.as_slice()))
        .collect()
}

/// An environment whose library holds `games`, each in a folder of its own but those of
/// `zipped`, which are ZIPs, and the system's directory.
async fn library(games: &[(&str, &GameFiles)], zipped: &[&str]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    crate::config::set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;
    let dat_path = write_dat(&env, "20260101", games);
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for (game_name, files) in games {
        let path = if zipped.contains(game_name) {
            let path = env.tmp_directory.join(format!("{game_name}.zip"));
            write_zip(&path, &borrowed(files), zip::CompressionMethod::Stored);
            path
        } else {
            let folder = env.tmp_directory.join(game_name);
            std::fs::create_dir(&folder).unwrap();
            for (name, bytes) in *files {
                std::fs::write(folder.join(name), bytes).unwrap();
            }
            folder
        };
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

/// The path in `folder` and the SHA1 of each of `files`.
fn files_in(folder: &str, files: &GameFiles) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(name, bytes)| (format!("{folder}/{name}"), rom_hashes(bytes).3))
        .collect()
}

/// Imports the DAT at `dat_path`, returning what was printed.
async fn update_dat(env: &mut TestEnv, dat_path: &Path) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.progress_bar = ProgressBar::hidden();
    term.contents()
}

/// The path in `folder` and the SHA1 of each of `game`'s files.
fn gdi_files(folder: &str, game: &SyntheticGdiGame) -> BTreeMap<String, String> {
    game.file_hashes
        .iter()
        .map(|(name, (_, sha1))| (format!("{folder}/{name}"), sha1.clone()))
        .collect()
}

/// The path and the SHA1 of each file in `system_directory`, its `Trash` included.
fn files_on_disk(system_directory: &Path) -> BTreeMap<String, String> {
    WalkDir::new(system_directory)
        .into_iter()
        .map(|entry| entry.unwrap().into_path())
        .filter(|path| path.is_file())
        .map(|path| {
            let (_, _, _, sha1) = rom_hashes(&std::fs::read(&path).unwrap());
            let path = path.strip_prefix(system_directory).unwrap();
            (path.to_str().unwrap().to_owned(), sha1)
        })
        .collect()
}

/// The path and the SHA1 the database has for each ROM that has a romfile.
async fn files_in_database(env: &mut TestEnv) -> BTreeMap<String, String> {
    let system = env.system().await;
    let mut files = BTreeMap::new();
    for rom in env.roms_with_romfiles(&system).await {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = romfile.path.strip_prefix(GDI_SYSTEM).unwrap();
        files.insert(path.trim_start_matches('/').to_owned(), rom.sha1.unwrap());
    }
    files
}

async fn completions(env: &mut TestEnv) -> BTreeMap<String, i64> {
    let system = env.system().await;
    find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .map(|game| (game.name, game.completion))
        .collect()
}

/// Checks that `output` warns once about each file of `left`, a path in `system_directory` and
/// the one it was to have, and about no other.
fn assert_taken_places(output: &str, system_directory: &Path, left: &[(&str, &str)]) {
    for (path, taken_path) in left {
        let warning = format!(
            "Target file \"{}\" already exists, leaving \"{}\" where it is",
            system_directory.join(taken_path).display(),
            system_directory.join(path).display()
        );
        assert_eq!(output.matches(&warning).count(), 1, "{warning}\n{output}");
    }
    assert_eq!(
        output.matches("already exists").count(),
        left.len(),
        "{output}"
    );
}
