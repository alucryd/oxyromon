//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod matrix;
mod test_amiga_disk_ores_to_one_ore;
mod test_amiga_disk_ores_under_the_games_name_to_one_ore;
mod test_amiga_disks_ore_recompress;
mod test_amiga_disks_ore_to_original;
mod test_amiga_disks_ore_to_sevenzip;
mod test_amiga_disks_to_ore;
mod test_chd_children_to_ore_before_parents;
mod test_chd_parents_to_chd_should_not_touch_parent;
mod test_chd_parents_to_iso;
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
mod test_original_to_sevenzip_zstd;
mod test_original_to_zip_fills_a_stub;
mod test_original_to_zip_multiple_roms;
mod test_original_to_zip_updates_existing_archive;
mod test_original_to_zip_with_correct_name;
mod test_original_to_zip_with_incorrect_name;
mod test_original_to_zip_zstd;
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
mod test_wua_rejected;
mod test_wua_to_ore_to_original;
mod test_wua_to_original;
mod test_wua_to_wux;
mod test_wud_to_ore_to_original;
mod test_zip_to_zip_should_do_nothing;

/// Each ROM of `game_name` with the path of the romfile holding it, if any, and
/// those files as they are on disk.
async fn game_state(
    env: &mut crate::test_support::TestEnv,
    system: &System,
    game_name: &str,
) -> (
    Vec<(PathBuf, u64, std::time::SystemTime)>,
    Vec<(String, Option<String>)>,
) {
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
    let mut files = crate::test_support::snapshot(&env.rom_directory);
    files.retain(|(file, ..)| {
        rows.iter()
            .filter_map(|(_, path)| path.as_ref())
            .any(|path| *file == env.rom_directory.join(path))
    });
    (files, rows)
}

/// Converts to `format` a loose GDI game of ISO data tracks, its sheet named
/// `gdi_name`, and a disc after it, and checks the GDI game alone is skipped.
async fn assert_loose_gdi_game_not_converted(format: &str, gdi_name: &str) {
    // given
    let mut env = crate::test_support::TestEnv::with_loose_gdi_game_and_disc(gdi_name).await;
    let system = env.system().await;
    let before = game_state(&mut env, &system, crate::test_support::GDI_GAME).await;
    assert_eq!((before.0.len(), before.1.len()), (4, 4));
    assert!(before.1.iter().all(|(_, path)| path.is_some()));

    // when
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["convert-roms", "-f", format, "-a"])
        .await
        .unwrap();

    // then
    assert_eq!(
        game_state(&mut env, &system, crate::test_support::GDI_GAME).await,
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
