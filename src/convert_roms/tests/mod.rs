//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

use crate::test_support::dir_entry_names;

/// A GDI game with an `IP.BIN`, imported as a ZIP and converted to its loose files.
async fn loose_gdi_game(
    env: &mut crate::test_support::TestEnv,
    game_name: &str,
    seed: u8,
) -> crate::test_support::SyntheticGdiGame {
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[crate::test_support::SyntheticGdiSpec {
            game_name,
            companion_name: Some("IP.BIN"),
            seed,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let game = set.games.into_iter().next().unwrap();
    env.import_roms(&[game.zip_path.as_path()]).await;
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    game
}

const BAD_GDI_GAME: &str = "Bad Game (USA)";
const GOOD_GDI_GAME: &str = "Good Game (USA)";

/// Two loose GDI games with an `IP.BIN` each, the first for a test to break;
/// returns their system's directory.
async fn loose_gdi_games(env: &mut crate::test_support::TestEnv) -> PathBuf {
    let spec = |game_name, seed| crate::test_support::SyntheticGdiSpec {
        game_name,
        companion_name: Some("IP.BIN"),
        seed,
        ..Default::default()
    };
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[spec(BAD_GDI_GAME, 63), spec(GOOD_GDI_GAME, 64)],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let archives: Vec<&Path> = set
        .games
        .iter()
        .map(|game| game.zip_path.as_path())
        .collect();
    env.import_roms(&archives).await;
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let system = env.system().await;
    env.system_directory(&system).await
}

/// The files and rows of every game but the good one of [`loose_gdi_games`].
async fn bad_gdi_game_state(
    env: &mut crate::test_support::TestEnv,
    system_directory: &Path,
) -> (
    Vec<(PathBuf, u64, std::time::SystemTime)>,
    Vec<(i64, String)>,
) {
    let files = crate::test_support::snapshot(system_directory)
        .into_iter()
        // a folder's time changes with its files, which are compared themselves
        .filter(|(path, ..)| path.is_file() && !path.to_string_lossy().contains(GOOD_GDI_GAME))
        .collect();
    let rows = env
        .romfiles()
        .await
        .into_iter()
        .filter(|romfile| !romfile.path.contains(GOOD_GDI_GAME))
        .map(|romfile| (romfile.id, romfile.path))
        .collect();
    (files, rows)
}

/// The files of `game_name`, and each of its ROMs with the path of the romfile
/// holding it, if any.
async fn game_state(
    env: &mut crate::test_support::TestEnv,
    system: &System,
    game_name: &str,
) -> (
    Vec<(PathBuf, u64, std::time::SystemTime)>,
    Vec<(String, Option<String>)>,
) {
    let mut files = crate::test_support::snapshot(&env.system_directory(system).await);
    files.retain(|(path, ..)| path.to_string_lossy().contains(game_name));
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == game_name)
        .unwrap();
    let mut rows = Vec::new();
    for rom in find_roms_by_game_id_no_parents(&mut env.connection, game.id).await {
        let path = match rom.romfile_id {
            Some(romfile_id) => Some(
                find_romfile_by_id(&mut env.connection, romfile_id)
                    .await
                    .path,
            ),
            None => None,
        };
        rows.push((rom.name, path));
    }
    rows.sort();
    (files, rows)
}

/// Each ROM of the bad game with the path of the romfile holding it, if any, and
/// the game's completion.
async fn bad_gdi_game_rows(
    env: &mut crate::test_support::TestEnv,
) -> (Vec<(String, Option<String>)>, i64) {
    let system = env.system().await;
    let (_, rows) = game_state(env, &system, BAD_GDI_GAME).await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let game = games.iter().find(|game| game.name == BAD_GDI_GAME).unwrap();
    (rows, game.completion)
}

/// Runs `args` on the games of [`loose_gdi_games`], and checks the first is
/// skipped with `warning`, its files and rows as they were.
async fn assert_bad_gdi_game_skipped(
    env: &mut crate::test_support::TestEnv,
    system_directory: &Path,
    args: &[&str],
    warning: &str,
) {
    let before = bad_gdi_game_state(env, system_directory).await;
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.run(args).await.unwrap();

    let output = term.contents();
    assert!(output.contains(warning), "{args:?}: {output}");
    assert!(output.contains("skipping"), "{args:?}: {output}");
    assert_eq!(
        bad_gdi_game_state(env, system_directory).await,
        before,
        "{args:?}"
    );
}

/// Converts to `format` a loose GDI game of ISO data tracks, its sheet named
/// `gdi_name`, and a disc after it, and checks the GDI game alone is skipped.
async fn assert_loose_gdi_game_not_converted(format: &str, gdi_name: &str) {
    // given
    let mut env = crate::test_support::TestEnv::with_loose_gdi_game_and_disc(gdi_name).await;
    let system = env.system().await;
    let before = game_state(&mut env, &system, "Dreamcast Game (USA)").await;
    assert_eq!(before.1.len(), 4);
    assert!(before.1.iter().all(|(_, path)| path.is_some()));

    // when
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["convert-roms", "-f", format, "-a"])
        .await
        .unwrap();

    // then
    assert_eq!(
        game_state(&mut env, &system, "Dreamcast Game (USA)").await,
        before
    );
    let output = term.contents();
    assert!(
        output.contains(&format!("GDI sets are not converted to {format}, skipping")),
        "{output}"
    );
    let disc = format!("z disc.{}", format.to_lowercase());
    assert!(
        env.romfiles()
            .await
            .iter()
            .any(|romfile| romfile.path.ends_with(&disc))
    );
}

/// Gives the first game's sheet other line endings, the tracks it lists
/// unchanged, for check-roms to move it to the trash.
async fn trash_bad_gdi_sheet(env: &mut crate::test_support::TestEnv, system_directory: &Path) {
    let sheet = system_directory.join(BAD_GDI_GAME).join("disc.gdi");
    let content = std::fs::read_to_string(&sheet).unwrap();
    std::fs::write(&sheet, content.replace('\n', "\r\n")).unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(system_directory.join("Trash").join("disc.gdi").is_file());
}

/// A CUE/BIN game's CHD whose DAT lists a ROM beside the sheet and the tracks,
/// its sheet and that ROM loose; returns its system's directory too.
async fn cue_bin_chd_and_extra_rom() -> (crate::test_support::TestEnv, PathBuf) {
    let mut env = crate::test_support::TestEnv::new().await;
    let extra = b"extra";
    let dat = std::fs::read_to_string(env.fixture_source("Test System (20200721).dat")).unwrap();
    let start = dat
        .find("\t<game name=\"Test Game (USA, Europe) (CUE BIN)\">")
        .unwrap();
    let end = start + dat[start..].find("\t</game>").unwrap();
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(
        &dat_path,
        format!(
            "{}{}{}",
            &dat[..end],
            crate::test_support::rom_entry("extra.rom", extra),
            &dat[end..]
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    let extra_path = env.tmp_directory.join("extra.rom");
    std::fs::write(&extra_path, extra).unwrap();
    env.import_roms(&[&chd_path, &cue_path, &extra_path]).await;
    assert_eq!(env.romfiles().await.len(), 3);
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

mod matrix;
mod test_amiga_disk_ores_to_one_ore;
mod test_amiga_disk_ores_under_the_games_name_to_one_ore;
mod test_amiga_disks_ore_recompress;
mod test_amiga_disks_ore_to_original;
mod test_amiga_disks_ore_to_sevenzip;
mod test_amiga_disks_to_ore;
mod test_chd_beside_loose_rom;
mod test_chd_children_to_ore_before_parents;
mod test_chd_parents_to_chd_should_not_touch_parent;
mod test_chd_parents_to_iso;
mod test_chd_to_original_existing_target;
mod test_cia_ore_round_trip_leaves_no_ticket;
mod test_cia_ticket_name_collision;
mod test_cia_to_ore_to_original;
mod test_game_exact;
mod test_gb_ore_to_sevenzip;
mod test_gb_to_ore_to_original;
mod test_gdi_archive_to_chd_existing_target;
mod test_gdi_bin_round_trip;
mod test_gdi_chd_companion_in_archive;
mod test_gdi_chd_corrupt_file;
mod test_gdi_chd_recompress;
mod test_gdi_chd_skips_unreadable_game;
mod test_gdi_chd_to_ore_skips_gdi_game;
mod test_gdi_chd_to_original_existing_target;
mod test_gdi_chd_without_sheet_to_ore_skips_game;
mod test_gdi_colliding_names_and_companions;
mod test_gdi_conversion_check_failure;
mod test_gdi_incomplete_to_archive;
mod test_gdi_iso_round_trip;
mod test_gdi_loose_to_chd;
mod test_gdi_loose_to_chd_skips_bad_game;
mod test_gdi_loose_to_ore_skips_game;
mod test_gdi_loose_to_rvz_skips_game;
mod test_gdi_loose_to_xso_skips_game;
mod test_gdi_partly_in_chd_to_archive_skips_game;
mod test_gdi_partly_in_chd_to_chd_skips_game;
mod test_gdi_partly_in_chd_to_original;
mod test_gdi_partly_in_trash;
mod test_gdi_to_chd_beside_a_disk;
mod test_gdi_trashed_game;
mod test_gdi_zip_to_chd_bad_companion;
mod test_gdi_zip_to_original_existing_target;
mod test_headered_nes_ore_to_original;
mod test_headered_nes_ore_to_zip;
mod test_headered_nes_to_ore;
mod test_headered_original_to_sevenzip;
mod test_headered_original_to_zip;
mod test_headered_sevenzip_to_original;
mod test_headered_sevenzip_to_zip;
mod test_iso_and_chd_to_chd;
mod test_iso_chd_to_ore_should_skip;
mod test_iso_to_chd_parents;
mod test_leftovers_commit_before_delete;
mod test_multiple_chds_in_game;
mod test_multiple_tracks_chd_to_chd;
mod test_multiple_tracks_chd_to_cso_should_do_nothing;
mod test_multiple_tracks_chd_to_cue_bin;
mod test_multiple_tracks_chd_to_ore;
mod test_multiple_tracks_chd_to_sevenzip_cue_bin;
mod test_multiple_tracks_chd_to_zso_should_do_nothing;
mod test_multiple_tracks_chd_with_extra_rom_to_ore;
mod test_multiple_tracks_cue_bin_to_chd;
mod test_multiple_tracks_cue_bin_to_ore;
mod test_multiple_tracks_ore_to_cue_bin;
mod test_multiple_tracks_ore_to_ore;
mod test_multiple_tracks_ore_to_sevenzip_cue_bin;
mod test_nes_to_ore;
mod test_no_check_flag;
mod test_nus_multi_version_to_ore;
mod test_nus_multi_version_to_sevenzip;
mod test_nus_multi_version_to_thin_ore;
mod test_nus_ore_recompress_with_kept_ticket;
mod test_nus_sevenzip_to_original;
mod test_nus_to_ore_to_original;
mod test_nus_to_sevenzip;
mod test_ore_persisted_beside_another_writer;
mod test_ore_store_batch_keeps_a_failed_games_source;
mod test_ore_store_recompress_keeps_the_sizes;
mod test_ore_store_to_original_removes_the_store;
mod test_original_to_sevenzip_zstd;
mod test_original_to_zip_fills_a_stub;
mod test_original_to_zip_multiple_roms;
mod test_original_to_zip_updates_existing_archive;
mod test_original_to_zip_with_correct_name;
mod test_original_to_zip_with_incorrect_name;
mod test_original_to_zip_zstd;
mod test_per_system_rom_directory;
mod test_records_system;
mod test_sevenzip_amiga_disks_to_ore;
mod test_sevenzip_amiga_disks_to_ore_store;
mod test_sevenzip_gb_to_ore;
mod test_sevenzip_gb_to_ore_store;
mod test_sevenzip_gb_to_ore_store_run;
mod test_sevenzip_multiple_tracks_cue_bin_to_chd;
mod test_sevenzip_to_zip_multiple_files;
mod test_single_image_to_ore_in_every_store_mode;
mod test_switch_nsp_to_ore_to_original;
mod test_wua_rejected;
mod test_wua_to_ore_to_original;
mod test_wua_to_original;
mod test_wua_to_wux;
mod test_wud_to_ore_to_original;
mod test_zip_to_zip_should_do_nothing;
