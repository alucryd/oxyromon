//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

use crate::test_support::{
    DAT, GameRoms, HD_DAT, LD_DAT, RecordingTerm, TestEnv, dir_entry_names, snapshot,
};
use sqlx::Connection;

/// A library of one game kept in a CHD that extracts to a single file, of
/// `extension`, and where converting it to `ORIGINAL` writes that file.
async fn chd_of_one_file(extension: &str) -> (TestEnv, PathBuf) {
    let (dat, name) = match extension {
        BIN_EXTENSION => (
            "Test System (20240229) (Single Track).dat",
            "Test Game (USA, Europe) (CUE BIN)",
        ),
        ISO_EXTENSION => (DAT, "Test Game (USA, Europe) (ISO)"),
        RDSK_EXTENSION => (HD_DAT, "Test Game (USA, Europe) (RDSK)"),
        RIFF_EXTENSION => (LD_DAT, "Test Game (USA, Europe) (LD)"),
        _ => unreachable!("no CHD extracts to \"{extension}\""),
    };
    let mut env = TestEnv::with_dat(dat).await;
    if extension == BIN_EXTENSION {
        for fixture in [
            "Test Game (USA, Europe) (Single Track).chd",
            "Test Game (USA, Europe) (Single Track).cue",
        ] {
            let path = env.fixture(fixture).await;
            env.import_roms(&[&path]).await;
        }
    } else {
        let chd_path = env.tmp_directory.join(format!("{name}.chd"));
        if extension == RIFF_EXTENSION {
            chd_rs::create_ld(
                &env.fixture_source(&format!("{name}.riff")),
                &chd_path,
                None,
                [u32::from_be_bytes(*b"avhu"), 0, 0, 0],
                None,
                &mut |_| {},
            )
            .unwrap();
        } else {
            env.fixture(&format!("{name}.chd")).await;
        }
        env.import_roms(&[&chd_path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join(format!("{name}.chd")).is_file());
    (env, system_directory.join(format!("{name}.{extension}")))
}

/// A library of `games`, their files loose, and its system's directory.
async fn loose_games(games: &[GameRoms<'_>]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "20261224", games).await;
    for (_, roms) in games {
        for (name, data) in *roms {
            let path = env.tmp_directory.join(name);
            std::fs::write(&path, data).unwrap();
            env.run(&["import-roms", "-u", "first", path.to_str().unwrap()])
                .await
                .unwrap();
        }
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

/// Has `check-roms` move the good file at `path` to `Trash`, as it does one it
/// can't read at that moment.
async fn trash_good_file(env: &mut TestEnv, path: &Path) {
    let system = env.system().await;
    let trash = env.system_directory(&system).await.join("Trash");
    let data = std::fs::read(path).unwrap();
    env.corrupt(path).await;
    env.run(&["check-roms", "-a"]).await.unwrap();
    let trashed_path = trash.join(path.file_name().unwrap());
    assert!(trashed_path.is_file());
    std::fs::write(trashed_path, data).unwrap();
}

/// Empties `Trash`, then checks that every ROM of the only game left whole is in
/// the archive at `path`, which passes `check-roms`.
async fn assert_archive_outlives_purge(env: &mut TestEnv, path: &Path, roms: usize) {
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    let stored_path = env.stored_path(path);
    let romfile = env
        .romfiles()
        .await
        .into_iter()
        .find(|romfile| romfile.path == stored_path)
        .unwrap();
    assert!(path.is_file());
    let system = env.system().await;
    let archived = env
        .roms_with_romfiles(&system)
        .await
        .iter()
        .filter(|rom| rom.romfile_id == Some(romfile.id))
        .count();
    assert_eq!(archived, roms);
}

/// Converts the library of `env` to `ORIGINAL` and checks that this prints
/// `message` and leaves the files and their rows as they were.
async fn assert_not_converted(env: &mut TestEnv, message: &str) {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let files = snapshot(&system_directory);
    let rows = env.rows().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    let output = term.contents();
    assert!(output.contains(message), "{output}");
    assert_eq!(snapshot(&system_directory), files);
    assert_eq!(env.rows().await, rows);
}

/// Another connection to the database of `env`, as another process has.
async fn other_connection(env: &mut TestEnv) -> SqliteConnection {
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    SqliteConnection::connect(&database).await.unwrap()
}

mod matrix;
mod test_amiga_disk_ores_to_one_ore;
mod test_amiga_disk_ores_under_the_games_name_to_one_ore;
mod test_amiga_disks_ore_recompress;
mod test_amiga_disks_ore_to_original;
mod test_amiga_disks_ore_to_sevenzip;
mod test_amiga_disks_to_ore;
mod test_arcade_in_trash_to_zip;
mod test_arcade_to_zip_folder;
mod test_arcade_to_zip_keeps_disk_chd;
mod test_arcade_to_zip_keeps_other_systems_chd;
mod test_chd_children_to_ore_before_parents;
mod test_chd_parents_to_chd_should_not_touch_parent;
mod test_chd_parents_to_iso;
mod test_chd_to_original_child_stored_meanwhile;
mod test_chd_to_original_converted_meanwhile;
mod test_chd_to_original_existing_target;
mod test_chd_to_original_failed_check;
mod test_chd_to_original_rows_not_stored;
mod test_cia_ore_round_trip_leaves_no_ticket;
mod test_cia_ticket_name_collision;
mod test_cia_to_ore_to_original;
mod test_game_exact;
mod test_gb_ore_to_sevenzip;
mod test_gb_to_ore_to_original;
mod test_gdi_loose_to_chd_skips_game;
mod test_gdi_loose_to_ore_skips_game;
mod test_gdi_loose_to_rvz_skips_game;
mod test_gdi_loose_to_xso_skips_game;
mod test_gdi_partly_in_chd_to_chd_skips_game;
mod test_headered_nes_ore_to_original;
mod test_headered_nes_ore_to_zip;
mod test_headered_nes_to_ore;
mod test_headered_original_to_sevenzip;
mod test_headered_original_to_zip;
mod test_headered_sevenzip_to_original;
mod test_headered_sevenzip_to_zip;
mod test_images_to_archives;
mod test_iso_chd_to_ore_should_skip;
mod test_iso_to_chd_parents;
mod test_leftovers_commit_before_delete;
mod test_leftovers_folder_gone;
mod test_multiple_tracks_chd_recompress_bad_track;
mod test_multiple_tracks_chd_to_chd;
mod test_multiple_tracks_chd_to_cso_should_do_nothing;
mod test_multiple_tracks_chd_to_cue_bin;
mod test_multiple_tracks_chd_to_ore;
mod test_multiple_tracks_chd_to_sevenzip_cue_bin;
mod test_multiple_tracks_chd_to_zso_should_do_nothing;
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
mod test_ore_store_batch_keeps_a_failed_games_source;
mod test_ore_store_recompress_keeps_the_sizes;
mod test_ore_store_to_original_removes_the_store;
mod test_ore_would_leave_out_sheet_skips_game;
mod test_original_to_sevenzip_zstd;
mod test_original_to_zip_fills_a_stub;
mod test_original_to_zip_multiple_roms;
mod test_original_to_zip_updates_existing_archive;
mod test_original_to_zip_with_correct_name;
mod test_original_to_zip_with_incorrect_name;
mod test_original_to_zip_zstd;
mod test_partly_in_trash_arcade_to_zip;
mod test_partly_in_trash_nus_to_sevenzip;
mod test_partly_in_trash_shared_file;
mod test_partly_in_trash_to_archive;
mod test_partly_in_trash_to_ore;
mod test_partly_in_trash_when_imported;
mod test_per_system_rom_directory;
mod test_persisted_beside_another_writer;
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
mod test_whole_in_trash_to_archive;
mod test_wua_rejected;
mod test_wua_to_ore_to_original;
mod test_wua_to_original;
mod test_wua_to_wux;
mod test_wud_to_ore_to_original;
mod test_zip_to_zip_should_do_nothing;

/// The library without `disc`: its files as they are on disk, and the paths of
/// its romfiles.
async fn library_without(
    env: &mut crate::test_support::TestEnv,
    disc: &str,
) -> (Vec<(PathBuf, u64, std::time::SystemTime)>, Vec<String>) {
    let mut files = crate::test_support::snapshot(&env.rom_directory);
    files.retain(|(path, ..)| path.is_file() && !path.ends_with(disc));
    let mut paths: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths.retain(|path| !path.ends_with(disc));
    paths.sort();
    (files, paths)
}

/// Converts to `format` a GDI game and a disc after it, and checks the GDI game
/// alone is skipped.
async fn assert_gdi_game_not_converted(mut env: crate::test_support::TestEnv, format: &str) {
    // given
    let before = library_without(&mut env, "z disc.iso").await;
    assert_eq!((before.0.len(), before.1.len()), (4, 4));
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", format, "-a"])
        .await
        .unwrap();

    // then
    let disc = format!("z disc.{}", format.to_lowercase());
    assert_eq!(library_without(&mut env, &disc).await, before);
    let output = term.contents();
    assert!(
        output.contains(&format!(
            "\"Dreamcast Game (USA)\" is a GDI set, not converted to {format}, skipping"
        )),
        "{output}"
    );
    assert!(
        env.romfiles()
            .await
            .iter()
            .any(|romfile| romfile.path.ends_with(&disc))
    );
}

/// [`assert_gdi_game_not_converted`] with a loose GDI game of ISO data tracks,
/// its sheet named `gdi_name`.
async fn assert_loose_gdi_game_not_converted(format: &str, gdi_name: &str) {
    let env = crate::test_support::TestEnv::with_loose_gdi_game_and_disc(gdi_name).await;
    assert_gdi_game_not_converted(env, format).await;
}
