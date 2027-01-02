//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

mod library_folder_support;
mod matrix;
mod patch_support;
mod strip_header_support;
mod test_amiga_disks_ore_to_original;
mod test_arcade_disks;
mod test_archive_in_the_library;
mod test_archive_of_a_game_in_two_archives;
mod test_archive_of_a_game_of_two_systems;
mod test_archive_over_a_link;
mod test_archive_over_another;
mod test_archive_packing_fails;
mod test_cd_chd_without_cue_skips_game;
mod test_cd_chd_without_cue_to_original;
mod test_cdn_without_ticket_to_cia;
mod test_chd_beside_other_roms;
mod test_chd_track_count_mismatch;
mod test_chd_without_cue_to_iso;
mod test_cia_ore_to_cia;
mod test_game_exact;
mod test_gdi_chd_archive_of_two_systems;
mod test_gdi_chd_from_cue_bin;
mod test_gdi_chd_place_taken;
mod test_gdi_chd_skips_game;
mod test_gdi_chd_to_archive;
mod test_gdi_chd_track_names;
mod test_gdi_chd_with_bad_sheet;
mod test_gdi_chd_with_patches;
mod test_gdi_disc_with_parent_to_chd;
mod test_gdi_loose_to_iso_skips_game;
mod test_gdi_loose_to_rvz_skips_game;
mod test_gdi_loose_to_wbfs_skips_game;
mod test_gdi_loose_to_xso_skips_game;
mod test_gdi_partly_in_chd_skips_game;
mod test_gdi_partly_in_xso_skips_game;
mod test_gdi_partly_in_xso_to_iso_skips_game;
mod test_gdi_set_exported_again;
mod test_gdi_set_place_taken;
mod test_gdi_set_skips_game;
mod test_gdi_set_strip_header;
mod test_gdi_set_to_chd;
mod test_gdi_set_to_gdi;
mod test_gdi_set_to_original;
mod test_gdi_set_unwritable_destination;
mod test_gdi_set_with_bad_sheet;
mod test_gdi_set_with_cue_sheet;
mod test_gdi_set_with_patches;
mod test_gdi_sheet_alone_to_gdi;
mod test_ld_chd_to_original;
mod test_library_folder;
mod test_library_folder_above;
mod test_library_folder_elsewhere;
#[cfg(unix)]
mod test_library_folder_symlinks;
mod test_merged_collision_to_original_and_zip;
mod test_merged_collision_zip_to_7z;
mod test_merged_to_original;
mod test_multiple_chds_in_game;
mod test_multiple_tracks_chd_to_cso_should_do_nothing;
mod test_multiple_tracks_chd_to_iso;
mod test_multiple_tracks_chd_to_zso_should_do_nothing;
mod test_multiple_tracks_cue_bin_to_gdi;
mod test_multiple_tracks_cue_bin_to_iso;
mod test_nus_missing_h3_to_original;
mod test_nus_ore_to_wua;
mod test_nus_sevenzip_to_original;
mod test_nus_stored_ticket_to_original;
mod test_nus_to_original;
mod test_nus_to_wua;
mod test_one_archive_without_rom;
mod test_ore_with_ore_update_to_wua;
mod test_original_to_zip_multiple_roms;
mod test_original_to_zip_with_correct_name;
mod test_original_to_zip_with_incorrect_name;
mod test_over_hard_links;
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
mod test_patch_wrong_source_in_ore_or_archive;
mod test_patch_wrong_source_skips_game;
mod test_patch_xdelta_to_sevenzip;
mod test_pick_format;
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
#[cfg(unix)]
mod test_strip_header_refuses_link_to_library_file;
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
mod test_to_iso_failing_keeps_earlier_export;
mod test_to_iso_failing_names_file;
mod test_to_iso_over_links;
mod test_two_games_colliding_on_a_loose_rom_name;
mod test_two_games_colliding_on_an_extracted_rom_name;
mod test_unsupported_system;
mod test_wua_to_nus;
mod test_wua_to_wux;
mod test_wux_to_nus;
mod test_wux_to_wua;
mod test_wux_to_wux_should_copy;
mod test_wux_with_stored_ticket_update_to_wua;
mod test_wux_with_ticketless_update_to_wua;
mod test_wux_with_update_in_per_system_rom_directory_to_wua;
mod test_wux_with_update_to_wua;

/// Exports to `format` a GDI game and a disc after it, and checks the GDI game
/// alone is skipped.
async fn assert_gdi_game_not_exported(mut env: crate::test_support::TestEnv, format: &str) {
    // given
    let destination = env.tmp_directory.join("export");
    std::fs::create_dir(&destination).unwrap();
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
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
        output.contains(&format!(
            "\"Dreamcast Game (USA)\" is a GDI set, not exported to {format}, skipping"
        )),
        "{output}"
    );
    assert_eq!(
        crate::test_support::dir_entry_names(&destination),
        HashSet::from([format!("z disc.{}", format.to_lowercase())])
    );
}

/// [`assert_gdi_game_not_exported`] with a loose GDI game of ISO data tracks,
/// its sheet named `gdi_name`.
async fn assert_loose_gdi_game_not_exported(format: &str, gdi_name: &str) {
    let env = crate::test_support::TestEnv::with_loose_gdi_game_and_disc(gdi_name).await;
    assert_gdi_game_not_exported(env, format).await;
}

/// Exports the system of `env` to `format`. Returns the names in the destination
/// and what was printed.
async fn export_system(
    env: &mut crate::test_support::TestEnv,
    format: &str,
) -> (HashSet<String>, String) {
    let destination = env.tmp_directory.join(format!("export-{format}"));
    std::fs::create_dir(&destination).unwrap();
    let output = export_system_to(env, &[format], &destination).await;
    (crate::test_support::dir_entry_names(&destination), output)
}

/// Exports the system of `env` to `destination`, with the format and the flags in
/// `args`. Returns what was printed.
async fn export_system_to(
    env: &mut crate::test_support::TestEnv,
    args: &[&str],
    destination: &Path,
) -> String {
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let destination = destination.to_str().unwrap();
    env.run(&[&["export-roms", "-s", "%", "-d", destination, "-f"], args].concat())
        .await
        .unwrap();
    term.contents()
}

/// A library of two GDI sets kept as `format`, and what they were imported from: "Game
/// A" of BIN tracks, and "Game B" of ISO tracks with an `IP.BIN`. Both have a
/// `disc.gdi` and a `track02.raw`.
async fn gdi_sets(
    format: &str,
) -> (
    crate::test_support::TestEnv,
    crate::test_support::SyntheticGdiSet,
) {
    gdi_sets_with(format, Default::default()).await
}

/// [`gdi_sets`], "Game A" having the sheet, the track names and the other files of
/// `spec`.
async fn gdi_sets_with(
    format: &str,
    spec: crate::test_support::SyntheticGdiSpec<'_>,
) -> (
    crate::test_support::TestEnv,
    crate::test_support::SyntheticGdiSet,
) {
    use crate::test_support::SyntheticGdiSpec;

    let mut env = crate::test_support::TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: "Game A",
                seed: 1,
                ..spec
            },
            SyntheticGdiSpec {
                game_name: "Game B",
                data_ext: "iso",
                data_sector_size: 2048,
                other_files: &[("IP.BIN", b"IP")],
                seed: 2,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&set.games[0].zip_path, &set.games[1].zip_path])
        .await;
    if format != "ZIP" {
        env.run(&["convert-roms", "-a", "-f", format])
            .await
            .unwrap();
    }
    (env, set)
}

/// Exports the library of `env` with `args`, as [`export_system_to`] does, and checks
/// that the library is as it was.
async fn export_gdi_games(
    env: &mut crate::test_support::TestEnv,
    args: &[&str],
    destination: &Path,
) -> String {
    let files = |directory: &Path| {
        // a folder's times change when a file comes and goes in it
        crate::test_support::snapshot(directory)
            .into_iter()
            .map(|(path, size, time)| (path.is_file().then_some((size, time)), path))
            .collect::<Vec<_>>()
    };
    let before = (files(&env.rom_directory), env.rows().await);
    let output = export_system_to(env, args, destination).await;
    let after = (files(&env.rom_directory), env.rows().await);
    assert_eq!(after, before);
    output
}

/// A new folder to export to.
fn new_destination(env: &crate::test_support::TestEnv, name: &str) -> PathBuf {
    let destination = env.tmp_directory.join(name);
    std::fs::create_dir(&destination).unwrap();
    destination
}

/// Checks that the files in `folder` are those of `game`, but for these `names`.
fn assert_gdi_folder_without(
    folder: &Path,
    game: &crate::test_support::SyntheticGdiGame,
    names: &[&str],
) {
    let mut files = game.file_hashes.clone();
    files.retain(|name, _| !names.contains(&name.as_str()));
    let exported: HashMap<String, (u64, String)> = crate::test_support::dir_entry_names(folder)
        .into_iter()
        .map(|name| {
            let data = std::fs::read(folder.join(&name)).unwrap();
            let (size, _, _, sha1) = crate::test_support::rom_hashes(&data);
            (name, (size as u64, sha1))
        })
        .collect();
    assert_eq!(exported, files, "{}", folder.display());
}

/// The formats that `export-roms` packs games in, and their extensions.
const ARCHIVE_FORMATS: [(&str, &str); 2] = [("ZIP", "zip"), ("7Z", "7z")];

/// Imports a DAT of these `games` for the `system`, and their ROMs as loose files.
async fn import_loose_games(
    env: &mut crate::test_support::TestEnv,
    system: &str,
    games: &[crate::test_support::GameRoms<'_>],
) {
    env.import_games_dat(system, "1", games).await;
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    for (name, data) in games.iter().flat_map(|(_, roms)| *roms) {
        std::fs::write(staging.join(name), data).unwrap();
    }
    env.run(&["import-roms", "-s", system, staging.to_str().unwrap()])
        .await
        .unwrap();
}

/// An arcade game with its ROMs in a ZIP and its disk in a CHD, and another game after it,
/// and the path of that ZIP, `game.zip`: the archive of the disk has the same name.
async fn with_rom_archive_and_disk() -> (crate::test_support::TestEnv, PathBuf) {
    let (mut env, staged) = crate::test_support::TestEnv::with_staged_arcade_games(true).await;
    env.import_roms(&[&staged]).await;
    env.run(&["rebuild-roms", "-a", "-m", "MERGED"])
        .await
        .unwrap();
    let romfiles = env.romfiles().await;
    let zip = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with("game.zip"))
        .unwrap();
    let zip_path = env.romfile_path(zip);
    (env, zip_path)
}

/// Exports every system of `env` to `format` in `destination`, which may have files,
/// and checks that the library is as it was.
async fn export_over(
    env: &mut crate::test_support::TestEnv,
    format: &str,
    destination: &Path,
) -> Result<()> {
    std::fs::create_dir_all(destination).unwrap();
    // a folder's time changes when something is staged in it
    let library_files = |env: &crate::test_support::TestEnv| {
        let mut entries = crate::test_support::snapshot(&env.rom_directory);
        entries.retain(|(path, ..)| !path.is_dir());
        entries
    };
    let files = library_files(env);
    let rows = env.rows().await;
    let result = env
        .run(&[
            "export-roms",
            "-s",
            "%",
            "-f",
            format,
            "-d",
            destination.to_str().unwrap(),
        ])
        .await;
    assert_eq!(library_files(env), files, "{format}");
    assert_eq!(env.rows().await, rows, "{format}");
    result
}

/// Checks that the archive at `path` holds these `roms`, in this order, and nothing else.
async fn assert_archive_holds(path: &Path, roms: &[(&str, &[u8])]) {
    let entries = parse_archive_entries(path).await.unwrap();
    let expected: Vec<(String, u64, String)> = roms
        .iter()
        .map(|(name, data)| {
            let (size, crc, ..) = crate::test_support::rom_hashes(data);
            ((*name).to_owned(), size as u64, crc)
        })
        .collect();
    assert_eq!(entries, expected, "{}", path.display());
}

/// The files the "Game B" of [`TestEnv::with_games_in_chds`] exports to.
///
/// [`TestEnv::with_games_in_chds`]: crate::test_support::TestEnv::with_games_in_chds
fn exported_game_b(format: &str) -> HashSet<String> {
    let names: &[&str] = match format {
        "7Z" => &["Game B.7z"],
        "CHD" => &["Game B.chd"],
        "GDI" => &["Game B.bin", "Game B.gdi"],
        "ISO" => &["Game B.iso"],
        "ORIGINAL" => &["Game B.bin", "Game B.cue"],
        "ZIP" => &["Game B.zip"],
        _ => unreachable!("no CD CHD exports to \"{format}\""),
    };
    names.iter().map(|&name| name.to_owned()).collect()
}

/// Exports to `format` a library where "Game A" has these `roms`, as
/// [`TestEnv::with_games_in_chds`] takes them, and checks that it alone is skipped,
/// with `warning`.
///
/// [`TestEnv::with_games_in_chds`]: crate::test_support::TestEnv::with_games_in_chds
async fn assert_game_a_not_exported(roms: &[(&str, bool)], format: &str, warning: &str) {
    // given
    let mut env = crate::test_support::TestEnv::with_games_in_chds(roms).await;

    // when
    let (exported, output) = export_system(&mut env, format).await;

    // then
    assert!(output.contains(warning), "{output}");
    assert_eq!(exported, exported_game_b(format));
}
#[cfg(feature = "server")]
mod test_command;
