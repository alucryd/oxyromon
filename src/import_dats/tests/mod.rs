//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;
use crate::import_roms::import_rom;
use crate::ore::AsOre;
use crate::test_support::{GameRoms, TestEnv, snapshot};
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
mod test_dat_parent_unreadable_name;
mod test_dat_path_traversal;
mod test_dat_serials;
mod test_dat_updated;
mod test_dat_updated_orphan_archive;
mod test_dat_updated_orphan_archive_mismatch;
mod test_dat_updated_orphan_chd;
mod test_dat_updated_orphan_chd_mismatch;
mod test_dat_updated_renamed_arcade;
mod test_dat_updated_renamed_cue_beside_ore;
mod test_dat_updated_renamed_cue_bin;
mod test_dat_updated_renamed_cue_chd;
mod test_dat_updated_renamed_cue_identical_tracks;
mod test_dat_updated_renamed_cue_into_ore;
mod test_dat_updated_renamed_cue_mismatch;
mod test_dat_updated_renamed_cue_same_game;
mod test_dat_updated_renamed_cue_shared_track;
mod test_dat_updated_renamed_cues_beside_ore;
mod test_dat_updated_renamed_disk_chd_place_taken;
#[cfg(unix)]
mod test_dat_updated_renamed_linked_disk_chd;
#[cfg(unix)]
mod test_dat_updated_renamed_linked_redump_chd;
#[cfg(unix)]
mod test_dat_updated_renamed_linked_rom;
mod test_dat_updated_renamed_onto_another_file;
mod test_dat_updated_renamed_subfolder;
mod test_dat_updated_rewritten_cue_same_name;
mod test_dat_updated_shared_archive;
mod test_dat_updated_shared_chd;
mod test_dat_updated_shared_cue_sheet;
mod test_dat_updated_shared_gdi_sheet;
mod test_dat_updated_shared_ore;
mod test_dat_updated_shared_rom;
mod test_dat_updated_traded_names;
mod test_dat_updated_traded_names_archive;
mod test_dat_updated_traded_names_chd;
mod test_dat_updated_traded_names_chd_delta;
mod test_dat_updated_traded_names_cue_bin;
mod test_dat_updated_traded_names_gdi;
mod test_dat_updated_traded_names_ore;
mod test_dat_updated_trashed_subfolder;
mod test_dat_updated_undeletable_subfolder;
mod test_regions_france_germany;
mod test_regions_world;
mod test_rename_cue_files;
mod test_zip_nested;
mod test_zip_update_known_system;
mod test_zip_update_unknown_system;

/// A file of the library or a ROM: its name, or its path under the system's
/// directory, and its bytes.
type NamedFile<'a> = (&'a str, &'a [u8]);

/// A cue sheet of a disc of its own, its `remark`, naming this `track`.
fn one_track_sheet(remark: &str, track: &str) -> Vec<u8> {
    format!("REM {remark}\nFILE \"{track}\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n")
        .into_bytes()
}

/// A library of these `games`, their ROMs loose.
async fn library_of(games: &[GameRoms<'_>]) -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "20260101", games).await;
    for (game, roms) in games {
        let directory = env.sibling_directory(game);
        for (name, data) in *roms {
            std::fs::write(directory.join(name), data).unwrap();
        }
        env.import_roms(&[&directory]).await;
    }
    env
}

/// A library of the `owned` games, which may share ROMs, their files loose, and of
/// `others`, listed since before the update and without a file.
async fn library_beside(owned: &[GameRoms<'_>], others: &[GameRoms<'_>]) -> TestEnv {
    let mut env = TestEnv::new().await;
    for (index, (game, roms)) in owned.iter().enumerate() {
        // one more game at a time: each ROM is then waited for by one game only
        env.import_games_dat("Test System", &format!("2025010{index}"), &owned[..=index])
            .await;
        let directory = env.sibling_directory(game);
        for (name, data) in *roms {
            std::fs::write(directory.join(name), data).unwrap();
        }
        env.import_roms(&[&directory]).await;
    }
    env.import_games_dat("Test System", "20250201", &[owned, others].concat())
        .await;
    env
}

/// The games of the DAT that are complete, by name.
async fn complete_games(env: &mut TestEnv) -> Vec<String> {
    let games = find_games(&mut env.connection).await.into_iter();
    games
        .filter(|game| game.completion == Completion::Full as i64)
        .map(|game| game.name)
        .collect()
}

/// Updates the DAT to one of these `games`, listed in reverse if `is_reversed`:
/// it is the order their files are moved in.
async fn update_games(env: &mut TestEnv, games: &[GameRoms<'_>], is_reversed: bool) {
    let mut games = games.to_vec();
    if is_reversed {
        games.reverse();
    }
    env.import_games_dat("Test System", "20260102", &games)
        .await;
}

/// The system's directory holds the `tracked` files, each with a row, the
/// `untracked` ones, which have none, and nothing else.
async fn assert_files(env: &mut TestEnv, tracked: &[NamedFile<'_>], untracked: &[NamedFile<'_>]) {
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let relative = |path: &Path| {
        let path = path.strip_prefix(&directory).unwrap();
        path.to_str().unwrap().to_owned()
    };

    let files: BTreeMap<String, Vec<u8>> = WalkDir::new(&directory)
        .into_iter()
        .map(|entry| entry.unwrap().into_path())
        .filter(|path| path.is_file())
        .map(|path| (relative(&path), std::fs::read(&path).unwrap()))
        .collect();
    let expected: BTreeMap<&str, &[u8]> = tracked.iter().chain(untracked).copied().collect();
    assert!(
        files.keys().eq(expected.keys()),
        "{:?} instead of {:?}",
        files.keys(),
        expected.keys()
    );
    for (name, data) in &files {
        assert!(data == expected[name.as_str()], "{name} has other bytes");
    }

    let mut rows = vec![];
    for romfile in env.romfiles().await {
        rows.push(relative(&env.romfile_path(&romfile)));
    }
    rows.sort();
    let mut tracked: Vec<&str> = tracked.iter().map(|(name, _)| *name).collect();
    tracked.sort();
    assert_eq!(rows, tracked);
}

/// Every game is complete, its ROMs' files hold what the DAT lists, and the
/// system's directory holds these `files` and nothing else, `Trash` included.
async fn assert_complete(env: &mut TestEnv, files: &[NamedFile<'_>]) {
    for game in find_games(&mut env.connection).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }
    let system = env.system().await;
    let trash = env.system_directory(&system).await.join("Trash");
    assert!(!trash.exists() || std::fs::read_dir(trash).unwrap().count() == 0);
    // it moves a file that is not its ROM's to the trash
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_files(env, files, &[]).await;
}

/// A CD's ROMs, by name: two tracks, then two cue sheets.
type CdRoms<'a> = [(&'a str, Vec<u8>)];

/// Imports a DAT of this `version` listing one `game` of `roms`.
async fn import_cd_dat(env: &mut TestEnv, version: &str, game: &str, roms: &CdRoms<'_>) {
    let roms: Vec<(&str, &[u8])> = roms
        .iter()
        .map(|(name, data)| (*name, data.as_slice()))
        .collect();
    env.import_games_dat("Test System", version, &[(game, &roms)])
        .await;
}

/// A library of the CD `Game`: the tracks of `roms` and its first cue sheet in an
/// ORE, its second one loose beside it.
async fn library_with_cue_beside_ore(roms: &CdRoms<'_>) -> TestEnv {
    let mut env = TestEnv::new().await;
    import_cd_dat(&mut env, "20261225", "Game", roms).await;
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ORE", system.id).await;
    for (name, roms) in [("first", &roms[..3]), ("second", &roms[3..])] {
        let directory = env.sibling_directory(name);
        for (name, data) in roms {
            std::fs::write(directory.join(name), data).unwrap();
        }
        env.import_roms(&[&directory]).await;
    }
    assert_eq!(env.romfiles().await.len(), 2);
    assert_cue_sheets_kept(&env, roms).await;
    env
}

/// `roms` under new `names`, in their order, the cue sheets naming the tracks by
/// theirs.
fn renamed_cd<'a>(roms: &CdRoms<'_>, names: &[&'a str]) -> Vec<(&'a str, Vec<u8>)> {
    let mut renamed_roms: Vec<(&str, Vec<u8>)> = names
        .iter()
        .zip(roms)
        .map(|(name, (_, data))| (*name, data.clone()))
        .collect();
    for (_, sheet) in &mut renamed_roms[2..] {
        let mut text = String::from_utf8(sheet.clone()).unwrap();
        for ((old_name, _), name) in roms[..2].iter().zip(names) {
            text = text.replace(old_name, name);
        }
        *sheet = text.into_bytes();
    }
    renamed_roms
}

/// Every cue sheet of `roms` is in the library as it was, loose or in an ORE.
async fn assert_cue_sheets_kept(env: &TestEnv, roms: &CdRoms<'_>) {
    let mut sheets = vec![];
    for (path, ..) in snapshot(&env.rom_directory) {
        if has_extension(&path, CUE_EXTENSION) {
            sheets.push(std::fs::read(&path).unwrap());
        } else if has_extension(&path, ORE_EXTENSION) {
            let directory = tempfile::TempDir::new_in(&env.tmp_directory).unwrap();
            let files = CommonRomfile::from_path(&path)
                .unwrap()
                .as_ore()
                .unwrap()
                .to_cue_bin_files(&env.progress_bar, &directory.path(), None)
                .await
                .unwrap();
            sheets.push(std::fs::read(&files.cue_romfile.path).unwrap());
        }
    }
    for (name, data) in &roms[2..] {
        assert!(sheets.contains(data), "\"{name}\" is lost");
    }
}

/// Every ROM of `roms` has a file, which holds what the DAT lists, and no other
/// file is left than the ORE, with the tracks and one cue sheet, and each other
/// sheet.
async fn assert_cd_complete(env: &mut TestEnv, roms: &CdRoms<'_>) {
    let system = env.system().await;
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), roms[2..].len());
    for romfile in &romfiles {
        assert!(
            env.romfile_path(romfile).is_file(),
            "{} is missing",
            romfile.path
        );
    }
    assert_eq!(env.roms_with_romfiles(&system).await.len(), roms.len());
    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"), "{}", romfile.path);
    }
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let directory = env.system_directory(&system).await;
    for (name, data) in roms {
        assert!(
            std::fs::read(directory.join(name)).unwrap() == *data,
            "{name}"
        );
    }
}
