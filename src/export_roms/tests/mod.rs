//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

use crate::chd::AsChd;
use crate::test_support::{
    RecordingTerm, SyntheticGdiGame, SyntheticGdiSpec, TestEnv, dir_entry_names, rom_hashes,
};
use std::collections::{HashMap, HashSet};
use std::io::Read;

const GDI_SYSTEM: &str = "Sega - Dreamcast";
const GDI_BIN_GAME: &str = "Bin Game (USA)";
const GDI_ISO_GAME: &str = "Iso Game (USA)";

async fn assert_gdrom_chd(path: &Path, expected_tracks: usize) {
    let chd = CommonRomfile::from_path(&path)
        .unwrap()
        .as_chd()
        .await
        .unwrap();
    assert!(
        chd.chd_type == ChdType::Cd,
        "expected CD CHD for {}",
        path.display()
    );
    assert!(chd.is_gdrom, "expected GD-ROM CHD for {}", path.display());
    assert_eq!(chd.track_count, expected_tracks, "{}", path.display());
}

fn assert_dir_hashes(dir: &Path, expected: &HashMap<String, (u64, String)>, skip: &[&str]) {
    let expected_names: HashSet<String> = expected
        .keys()
        .filter(|name| !skip.contains(&name.as_str()))
        .cloned()
        .collect();
    assert_eq!(dir_entry_names(dir), expected_names);
    for name in &expected_names {
        let data = std::fs::read(dir.join(name)).unwrap();
        let (size, _, _, sha1) = rom_hashes(&data);
        assert_eq!(
            (size as u64, sha1),
            expected[name],
            "hash mismatch for \"{}\" in \"{}\"",
            name,
            dir.display()
        );
    }
}

fn assert_zip_hashes(zip_path: &Path, expected: &HashMap<String, (u64, String)>) {
    let file = std::fs::File::open(zip_path).unwrap();
    let mut archive = zip::ZipArchive::new(file).unwrap();
    let mut actual_names = HashSet::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        let (size, _, _, sha1) = rom_hashes(&data);
        assert_eq!(
            (size as u64, sha1),
            expected[&name],
            "hash mismatch for \"{}\" in \"{}\"",
            name,
            zip_path.display()
        );
        actual_names.insert(name);
    }
    let expected_names: HashSet<String> = expected.keys().cloned().collect();
    assert_eq!(actual_names, expected_names);
}

/// Two GDI games, of BIN tracks and of ISO tracks with an `IP.BIN`, sharing
/// their audio track; their DAT is imported, not their files.
async fn gdi_games() -> (TestEnv, SyntheticGdiGame, SyntheticGdiGame) {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        GDI_SYSTEM,
        &[
            SyntheticGdiSpec {
                game_name: GDI_BIN_GAME,
                seed: 41,
                shared_audio_seed: Some(90),
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: GDI_ISO_GAME,
                data_ext: "iso",
                data_sector_size: 2048,
                companion_name: Some("IP.BIN"),
                seed: 42,
                shared_audio_seed: Some(90),
                reverse_dat_order: true,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let mut games = set.games.into_iter();
    let bin_game = games.next().unwrap();
    let iso_game = games.next().unwrap();
    (env, bin_game, iso_game)
}

/// Exports the system's games to `format` in a directory of their own, returned
/// with what was printed.
async fn export_system(env: &mut TestEnv, format: &str) -> (PathBuf, String) {
    let destination = env.tmp_directory.join(format!("export-{format}"));
    std::fs::create_dir(&destination).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let system = env.system().await;
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        format,
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();
    (destination, term.contents())
}

async fn export_gdi_games(env: &mut TestEnv, format: &str) -> PathBuf {
    let destination = env.tmp_directory.join(format!("export-{format}"));
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        GDI_SYSTEM,
        "-f",
        format,
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();
    destination
}

/// Checks `destination` holds both GDI games' CHDs, each a 3-track GD-ROM.
async fn assert_gdi_chds(destination: &Path) {
    assert_eq!(
        dir_entry_names(destination),
        HashSet::from([format!("{GDI_BIN_GAME}.chd"), format!("{GDI_ISO_GAME}.chd")])
    );
    assert_gdrom_chd(&destination.join(format!("{GDI_BIN_GAME}.chd")), 3).await;
    assert_gdrom_chd(&destination.join(format!("{GDI_ISO_GAME}.chd")), 3).await;
}

/// Checks `destination` holds a folder for each GDI game, its files as `format`
/// exports them: `GDI` leaves the `IP.BIN` out, `ORIGINAL` keeps it.
fn assert_gdi_folders(
    destination: &Path,
    bin_game: &SyntheticGdiGame,
    iso_game: &SyntheticGdiGame,
    format: &str,
) {
    assert_eq!(
        dir_entry_names(destination),
        HashSet::from([GDI_BIN_GAME.to_owned(), GDI_ISO_GAME.to_owned()])
    );
    let skip: &[&str] = if format == "GDI" { &["IP.BIN"] } else { &[] };
    assert_dir_hashes(&destination.join(GDI_BIN_GAME), &bin_game.file_hashes, &[]);
    assert_dir_hashes(&destination.join(GDI_ISO_GAME), &iso_game.file_hashes, skip);
}

/// Exports both GDI games to `format`, checking the bad one is skipped with
/// `warning` and leaves nothing: only `expected` is in the directory returned.
async fn assert_only_exported(
    env: &mut TestEnv,
    format: &str,
    warning: &str,
    expected: &str,
) -> PathBuf {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let destination = export_gdi_games(env, format).await;
    let output = term.contents();
    assert!(output.contains(warning), "{format}: {output}");
    assert!(output.contains("skipping"), "{format}: {output}");
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from([expected.to_owned()]),
        "{format}"
    );
    destination
}

/// Exports to `format` a loose GDI game of ISO data tracks, its sheet named
/// `gdi_name`, and a disc after it, and checks the GDI game alone is skipped.
async fn assert_loose_gdi_game_not_exported(format: &str, gdi_name: &str) {
    // given
    let mut env = TestEnv::with_loose_gdi_game_and_disc(gdi_name).await;
    let destination = env.tmp_directory.join("export");
    std::fs::create_dir(&destination).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&[
        "export-roms",
        "-s",
        "%",
        "-f",
        format,
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains(&format!("GDI sets are not exported to {format}, skipping")),
        "{output}"
    );
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from([format!("z disc.{}", format.to_lowercase())])
    );
}

mod matrix;
mod patch_support;
mod strip_header_support;
mod test_amiga_disks_ore_to_original;
mod test_arcade_game_with_two_disks;
mod test_arcade_zip_and_chd;
mod test_cdn_without_ticket_to_cia;
mod test_chd_beside_loose_rom;
mod test_chd_without_cue_to_iso;
mod test_cia_ore_to_cia;
mod test_game_exact;
mod test_gdi_chd_companion_in_archive;
mod test_gdi_chd_missing;
mod test_gdi_chd_missing_companion;
mod test_gdi_chd_skips_unreadable_game;
mod test_gdi_chd_to_chd;
mod test_gdi_chd_to_gdi;
mod test_gdi_chd_to_original;
mod test_gdi_chd_to_zip;
mod test_gdi_loose_missing_track;
mod test_gdi_loose_to_chd;
mod test_gdi_loose_to_gdi;
mod test_gdi_loose_to_gdi_with_bad_sheet;
mod test_gdi_loose_to_iso_skips_game;
mod test_gdi_loose_to_original;
mod test_gdi_loose_to_rvz_skips_game;
mod test_gdi_loose_to_wbfs_skips_game;
mod test_gdi_loose_to_xso_skips_game;
mod test_gdi_partly_in_chd_skips_game;
mod test_gdi_partly_in_chd_to_chd_skips_game;
mod test_gdi_zip_to_chd;
mod test_gdi_zip_to_gdi;
mod test_gdi_zip_to_original;
mod test_iso_and_chd_to_chd;
mod test_merged_collision_to_original_and_zip;
mod test_merged_collision_zip_to_7z;
mod test_merged_to_original;
mod test_multiple_tracks_chd_to_cso_should_do_nothing;
mod test_multiple_tracks_chd_to_zso_should_do_nothing;
mod test_multiple_tracks_cue_bin_to_gdi;
mod test_multiple_tracks_cue_bin_to_iso;
mod test_nus_missing_h3_to_original;
mod test_nus_ore_to_wua;
mod test_nus_sevenzip_to_original;
mod test_nus_stored_ticket_to_original;
mod test_nus_to_original;
mod test_nus_to_wua;
mod test_ore_with_ore_update_to_wua;
mod test_original_to_zip_multiple_roms;
mod test_original_to_zip_with_correct_name;
mod test_original_to_zip_with_incorrect_name;
mod test_patch_alloy_recipe_is_skipped;
mod test_patch_bps_for_headerless_rom;
mod test_patch_bps_to_original;
mod test_patch_chain_to_zip;
mod test_patch_chd_to_original;
mod test_patch_failed_chain_leaves_no_tmp_files;
mod test_patch_failed_track_leaves_no_disc;
mod test_patch_file_refuses_library_file;
mod test_patch_then_strip_header;
mod test_patch_unsupported_format_bails;
mod test_patch_wrong_source_skips_game;
mod test_patch_xdelta_to_sevenzip;
mod test_resolve_ore_extracted_path_mismatch_bails;
mod test_resolve_ore_extracted_path_single_file_fallback;
mod test_sevenzip_multiple_tracks_cue_bin_to_chd;
mod test_sevenzip_multiple_tracks_cue_bin_to_iso;
mod test_single_track_cue_bin_to_iso;
mod test_strip_header_already_headerless_passthrough;
mod test_strip_header_archive_sibling_fallback;
mod test_strip_header_corrupt_source_to_original_preserves_destination;
mod test_strip_header_corrupt_source_to_zip_preserves_destination;
mod test_strip_header_loose_to_original;
mod test_strip_header_loose_to_zip_and_sevenzip;
mod test_strip_header_multi_rom_to_sevenzip;
mod test_strip_header_multi_rom_to_zip;
mod test_strip_header_multi_rule_non_nes;
mod test_strip_header_non_positive_header_size_skips;
mod test_strip_header_ore_to_original;
mod test_strip_header_ore_to_zip;
mod test_strip_header_reexport_sevenzip_replaces_cleanly;
mod test_strip_header_reexport_zip_replaces_cleanly;
mod test_strip_header_refuses_overwrite_library_original;
mod test_strip_header_refuses_overwrite_library_zip;
mod test_strip_header_refuses_overwrite_unselected_library_file;
mod test_strip_header_sevenzip_to_original;
mod test_strip_header_sevenzip_to_sevenzip;
mod test_strip_header_system_without_header_skips;
mod test_strip_header_unsupported_format_bails;
mod test_strip_header_writer_already_headerless;
mod test_strip_header_writer_checksum_mismatch;
mod test_strip_header_writer_ignores_symlinked_part_file;
mod test_strip_header_writer_matching_header;
mod test_strip_header_writer_missing_hashes;
mod test_strip_header_writer_multi_rule;
mod test_strip_header_writer_truncated_source;
mod test_strip_header_zip_to_original;
mod test_strip_header_zip_to_zip;
mod test_thin_ore_to_original_and_ore;
mod test_two_chds_to_iso;
mod test_two_games_colliding_on_a_loose_rom_name;
mod test_two_games_colliding_on_an_extracted_rom_name;
mod test_wua_to_nus;
mod test_wua_to_wux;
mod test_wux_to_nus;
mod test_wux_to_wua;
mod test_wux_to_wux_should_copy;
mod test_wux_with_stored_ticket_update_to_wua;
mod test_wux_with_ticketless_update_to_wua;
mod test_wux_with_update_in_per_system_rom_directory_to_wua;
mod test_wux_with_update_to_wua;
