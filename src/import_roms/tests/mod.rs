//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

pub(crate) mod merged_fixture;
#[cfg(unix)]
mod test_chd_symlink_in_second_system;
mod test_cia;
mod test_cia_already_imported;
mod test_cia_multi_version;
mod test_cia_multi_version_missing;
mod test_cia_multi_version_same_size;
mod test_cia_unknown;
mod test_cso;
mod test_disk_chd_already_a_redump_game;
mod test_disk_chd_destination_taken;
#[cfg(unix)]
mod test_disk_chd_in_symlinked_system_directory;
#[cfg(unix)]
mod test_disk_chd_linked_by_two_games;
#[cfg(unix)]
mod test_disk_chd_linked_matches_redump;
#[cfg(unix)]
mod test_disk_chd_linked_past_a_missing_disk;
// linux's canonicalize keeps the case it is given, so the name reads as another file's there
#[cfg(target_os = "macos")]
mod test_disk_chd_name_differs_in_case_only;
#[cfg(unix)]
mod test_disk_chd_outside_the_library;
#[cfg(unix)]
mod test_disk_chd_resized;
#[cfg(unix)]
mod test_disk_chd_symlink_in_symlinked_system_directory;
#[cfg(unix)]
mod test_disk_chd_symlink_to_another_games_disk;
#[cfg(unix)]
mod test_disk_chd_symlink_to_destination;
#[cfg(unix)]
mod test_disk_chd_two_games_symlinked_system;
mod test_gb_ore;
mod test_gdi_chd;
mod test_gdi_chd_beside_a_disk;
mod test_gdi_chd_of_a_disk;
mod test_gdi_chd_skipped_track;
mod test_gdi_chd_then_sort;
mod test_gdi_chd_with_shared_track;
mod test_gdi_chd_without_sheet_prefer_original;
mod test_gdi_folder_alike_games;
mod test_gdi_folder_imported_again;
mod test_gdi_folder_imported_again_alike_games;
mod test_gdi_folder_imported_again_missing_track;
mod test_gdi_folder_imported_again_other_roms;
mod test_gdi_folder_imported_again_shared_track;
mod test_gdi_folder_imported_again_tracks_in_chd;
mod test_gdi_folder_in_library_alike_game;
mod test_gdi_folder_in_library_duplicate_track;
mod test_gdi_folder_in_library_empty_file;
mod test_gdi_folder_in_library_forced;
mod test_gdi_folder_in_library_missing_track;
mod test_gdi_folder_in_library_other_system;
mod test_gdi_folder_in_library_shared_tracks;
mod test_gdi_folder_in_library_swapped_tracks;
mod test_gdi_folder_in_library_swapped_tracks_prefer_format;
mod test_gdi_folder_in_library_taken_name;
#[cfg(unix)]
mod test_gdi_folder_in_library_unreadable_track;
mod test_gdi_folder_in_library_uppercase_sheet;
mod test_gdi_folder_taken_names;
mod test_gdi_folder_two_systems;
mod test_gdi_folder_unmatched_sheet;
mod test_gdi_folder_unreadable_sheet;
mod test_gdi_folder_with_other_roms;
mod test_gdi_folder_with_shared_tracks;
mod test_gdi_mixed_directory;
mod test_gdi_tracks_without_sheet_prefer_format;
mod test_gdi_tracks_without_sheet_swapped;
mod test_gdi_tracks_without_sheet_uppercase;
mod test_gdi_zip_imported_again;
mod test_gdi_zip_imported_again_onto_a_file;
mod test_gdi_zip_onto_a_file;
mod test_gdi_zip_onto_an_identical_file;
mod test_gdi_zip_with_unknown_file;
mod test_gdrom_chd_game_without_sheet;
mod test_gdrom_chd_redump_duplicate;
mod test_gdrom_chd_skipped_as_cue_bin;
mod test_headered_prefer_format_converts_on_import;
mod test_identical_tracks_archive;
mod test_identical_tracks_chd;
mod test_identical_tracks_loose;
mod test_identical_tracks_loose_partial;
mod test_identical_tracks_ore;
mod test_identical_tracks_surplus;
mod test_in_place_backslash_member;
mod test_in_place_corrupt_zip;
mod test_in_place_duplicate_ambiguous_and_unknown_stem;
mod test_in_place_force_zero_match;
mod test_in_place_incomplete_and_retry;
mod test_in_place_merged;
mod test_in_place_per_system_same_path;
mod test_in_place_preconditions;
mod test_in_place_refuses_unsafe_members;
mod test_in_place_rejects_crc_only_match;
mod test_in_place_shared_clone_subfolder;
mod test_in_place_skips_non_zip_and_auto_convert;
mod test_in_place_skips_trash;
mod test_in_place_split_clone_override;
mod test_in_place_split_to_merged_in_one_run;
mod test_iso_chd;
mod test_iso_chd_duplicate_delete;
mod test_iso_chd_duplicate_trash;
mod test_iso_chd_unknown;
mod test_mame;
mod test_mame_cd_chd;
mod test_mame_cd_chd_copy_matches_redump;
mod test_mame_cd_chd_delta_duplicate;
mod test_mame_cd_chd_delta_imported_other_system;
mod test_mame_cd_chd_duplicate;
mod test_mame_cd_chd_skipped;
mod test_mame_chd;
mod test_mame_chd_missing_disk;
mod test_mame_dvd_chd;
mod test_mame_dvd_chd_copy_matches_redump;
mod test_mame_dvd_chd_delta_imported_other_system;
mod test_mame_hd_chd_duplicate;
mod test_mame_mixed;
mod test_multiple_tracks_chd;
mod test_multiple_tracks_chd_left_to_sort_roms;
mod test_multiple_tracks_ore;
mod test_multiple_tracks_ore_dump_cue;
mod test_multiple_tracks_ore_onto_a_file;
mod test_non_arcade_disk_chds_one_game;
mod test_non_arcade_disk_chds_same_name;
#[cfg(unix)]
mod test_non_utf8_filename;
mod test_none_selected;
mod test_nus;
mod test_nus_dsi_multi_version_missing;
mod test_nus_dsi_multi_version_zip;
mod test_nus_dsi_multi_version_zip_per_system_rom_directory;
mod test_nus_missing_h3;
mod test_nus_move_failure_keeps_committed_moves;
mod test_nus_multi_version;
mod test_nus_multi_version_missing;
mod test_nus_multi_version_missing_ticket;
mod test_nus_multi_version_per_system_rom_directory;
mod test_nus_ore;
mod test_nus_ore_onto_a_file;
mod test_nus_unlisted_ticket;
mod test_ore;
mod test_ore_set;
mod test_ore_set_onto_a_file;
mod test_original;
mod test_original_delete;
mod test_original_headered;
mod test_original_shared;
mod test_original_trash;
mod test_per_system_rom_directory;
mod test_prefer_format;
mod test_records_system;
mod test_redump_cd_chd_no_spurious_warning;
mod test_relink_global_relative_row;
mod test_relink_records_system;
mod test_relink_skips_another_files_row;
mod test_rvz;
mod test_rvz_as_is;
mod test_sevenzip_multiple_files_full_game;
mod test_sevenzip_multiple_files_headered_mixed_games;
mod test_sevenzip_multiple_files_mixed_games;
mod test_sevenzip_multiple_files_partial_game;
mod test_sevenzip_single_file;
mod test_sevenzip_single_file_headered;
mod test_single_gdi_in_dir;
mod test_single_track_chd;
mod test_skips_only_its_own_row;
mod test_skips_only_its_own_row_with_system;
mod test_unattended_first_closest;
mod test_unknown_system;
mod test_wua;
mod test_wux;
mod test_zip_duplicate_and_skipped;
mod test_zip_duplicates_only;
mod test_zip_partly_imported;
mod test_zip_single_file;
mod test_zip_single_file_extract;
mod test_zip_special_characters;
mod test_zso;

/// The CD CHD that [`import_mame_cd_dat`] lists as a disk.
const MAME_CD_CHD: &str = "Test Game (USA, Europe) (Multiple Tracks).chd";

/// A MAME DAT whose `sfiii3` has one CD `<disk>`, `cap-33s-2.v1`, the multiple
/// tracks CHD, imported: its system.
async fn import_mame_cd_dat(env: &mut crate::test_support::TestEnv) -> System {
    let sha1 = crate::test_support::chd_sha1(&env.fixture_source(MAME_CD_CHD)).await;
    env.import_mame_disk_dat(
        "Test System (MAME CD CHD)",
        &[("sfiii3", None, &[("cap-33s-2.v1", &sha1)])],
    )
    .await;
    env.system().await
}

/// The disk of [`import_mame_cd_dat`] is linked to the one file its game's
/// folder holds, under the disk's name.
#[cfg(unix)]
async fn assert_mame_cd_chd_imported_in_place(
    env: &mut crate::test_support::TestEnv,
    system: &System,
) {
    let game_directory = env.system_directory(system).await.join("sfiii3");
    let file_names: Vec<OsString> = std::fs::read_dir(&game_directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(file_names, ["cap-33s-2.v1.chd"]);
    let romfile = env.single_romfile().await;
    assert_eq!(
        env.romfile_path(&romfile),
        game_directory.join("cap-33s-2.v1.chd")
    );
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
}

/// A CD CHD and a delta CHD of it in the temporary directory, as
/// `(parent, clone)`: the clone differs in one sector and reads the others
/// from the parent, so it cannot be read without it.
fn create_parent_and_delta_cd(env: &crate::test_support::TestEnv) -> (PathBuf, PathBuf) {
    let parent_data: Vec<u8> = (0..64 * 2352).map(|offset| (offset / 97) as u8).collect();
    let mut clone_data = parent_data.clone();
    clone_data[2352..2 * 2352].fill(0xFE);
    let mut parent = None;
    let [parent_chd, clone_chd] =
        [("parent", parent_data), ("clone", clone_data)].map(|(name, data)| {
            let cue_path = env.tmp_directory.join(format!("{name}.cue"));
            let chd_path = env.tmp_directory.join(format!("{name}.chd"));
            std::fs::write(env.tmp_directory.join(format!("{name}.bin")), data).unwrap();
            std::fs::write(
                &cue_path,
                format!(
                    "FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
                ),
            )
            .unwrap();
            chd_rs::create_cd(
                &cue_path,
                &chd_path,
                8 * chd_rs::CD_FRAME_SIZE,
                [u32::from_be_bytes(*b"cdzl"), 0, 0, 0],
                parent.as_mut(),
                &mut |_| {},
            )
            .unwrap();
            parent = Some(chd_rs::Chd::open(&chd_path).unwrap());
            chd_path
        });
    (parent_chd, clone_chd)
}

/// A DVD CHD and a delta CHD of it in the temporary directory, as
/// `(parent, clone)`: the clone differs in one sector and reads the others
/// from the parent, so it cannot be read without it.
fn create_parent_and_delta_dvd(env: &crate::test_support::TestEnv) -> (PathBuf, PathBuf) {
    let parent_data: Vec<u8> = (0..64 * 2048).map(|offset| (offset / 97) as u8).collect();
    let mut clone_data = parent_data.clone();
    clone_data[2048..2 * 2048].fill(0xFE);
    let mut parent = None;
    let [parent_chd, clone_chd] =
        [("parent", parent_data), ("clone", clone_data)].map(|(name, data)| {
            let iso_path = env.tmp_directory.join(format!("{name}.iso"));
            let chd_path = env.tmp_directory.join(format!("{name}.chd"));
            std::fs::write(&iso_path, data).unwrap();
            chd_rs::create_dvd(
                &iso_path,
                &chd_path,
                2 * 2048,
                [u32::from_be_bytes(*b"zlib"), 0, 0, 0],
                parent.as_mut(),
                &mut |_| {},
            )
            .unwrap();
            parent = Some(chd_rs::Chd::open(&chd_path).unwrap());
            chd_path
        });
    (parent_chd, clone_chd)
}

/// Imports a MAME parent's CHD and its clone's delta CHD, each into its own
/// game's folder, then the clone's folder again with `-f`, narrowed to a
/// system that does not list the delta, and once more with `-t`: asserts that
/// the delta, whose image cannot be read away from its parent's CHD, is left
/// where it is each time, still its disk's file.
async fn assert_imported_lone_delta_stays(
    env: &mut crate::test_support::TestEnv,
    parent_chd: &Path,
    clone_chd: &Path,
) {
    let parent_sha1 = crate::test_support::chd_sha1(parent_chd).await;
    let clone_sha1 = crate::test_support::chd_sha1(clone_chd).await;
    env.import_mame_disk_dat(
        "Test System (MAME CHD)",
        &[
            ("parent", None, &[("parentdisk", &parent_sha1)]),
            ("clone", Some("parent"), &[("clonedisk", &clone_sha1)]),
        ],
    )
    .await;
    env.import_roms(&[parent_chd, clone_chd]).await;
    let system = env.system().await;
    let clone_directory = env.system_directory(&system).await.join("clone");
    assert!(clone_directory.join("clonedisk.chd").is_file());
    env.import_game_disk_dat(
        "Other System (Software List)",
        &[(
            "xgame",
            None,
            &[("xdisk", "0000000000000000000000000000000000000001")],
        )],
    )
    .await;
    let files = crate::test_support::snapshot(&env.rom_directory);
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);

    for flags in [&["-f"][..], &["-f", "-t"]] {
        let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let mut args = vec!["import-roms", "-s", "Other System (Software List)"];
        args.extend(flags);
        args.push(clone_directory.to_str().unwrap());
        env.run(&args).await.unwrap();

        assert_eq!(
            crate::test_support::snapshot(&env.rom_directory),
            files,
            "{flags:?}"
        );
        let romfiles_after = env.romfiles().await;
        assert_eq!(romfiles_after.len(), 2, "{flags:?}");
        for (before, after) in romfiles.iter().zip(&romfiles_after) {
            assert_eq!((after.id, &after.path), (before.id, &before.path));
        }
        assert_eq!(env.roms_with_romfiles(&system).await.len(), 2, "{flags:?}");
        let output = term.contents();
        assert!(
            output.contains("Already imported")
                && !output.contains("No match")
                && !output.contains("Extracting"),
            "unexpected output with {flags:?}:\n{output}"
        );
    }
}

/// A software list's DAT, a system that is not arcade, whose `games` list
/// their disks as `(disk, fixture)`, the fixture 0 for the ISO CHD and 1 for
/// the single track CHD, imported, and both CHDs copied to the temporary
/// directory: the system, its directory and the copies.
async fn non_arcade_disk_chds(
    env: &mut crate::test_support::TestEnv,
    games: &[(&str, &[(&str, usize)])],
) -> (System, PathBuf, Vec<PathBuf>) {
    let fixtures = [
        "Test Game (USA, Europe) (ISO).chd",
        "Test Game (USA, Europe) (Single Track).chd",
    ];
    let mut sha1s = Vec::new();
    for fixture in fixtures {
        sha1s.push(crate::test_support::chd_sha1(&env.fixture_source(fixture)).await);
    }
    let disks: Vec<Vec<(&str, &str)>> = games
        .iter()
        .map(|(_, disks)| {
            disks
                .iter()
                .map(|(disk, fixture)| (*disk, sha1s[*fixture].as_str()))
                .collect()
        })
        .collect();
    let games: Vec<crate::test_support::MameMachine> = games
        .iter()
        .zip(&disks)
        .map(|((game, _), disks)| (*game, None, disks.as_slice()))
        .collect();
    env.import_game_disk_dat("Test System (Software List)", &games)
        .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let mut paths = Vec::new();
    for fixture in fixtures {
        paths.push(env.fixture(fixture).await);
    }
    (system, system_directory, paths)
}

/// Imports the folder of a MAME system whose `games`, in the DAT's order, list
/// one disk, its CHD at its place in the folder of `file_game` and a symlink to
/// it in each other's, and asserts that all of them stay as they were and that
/// each disk imported leads to the CHD. The folders are created in the order of
/// their names, not the DAT's: a filesystem that lists them as they were created
/// then reads them in one order in every layout of the same games.
#[cfg(unix)]
async fn assert_linked_disk_chd_stays(games: &[&str], file_game: &str) {
    let mut env = crate::test_support::TestEnv::new().await;
    let source = env.fixture_source("Test Game (USA, Europe) (ISO).chd");
    let sha1 = crate::test_support::chd_sha1(&source).await;
    let disks = [("dvddisk", sha1.as_str())];
    let machines: Vec<crate::test_support::MameMachine> = games
        .iter()
        .map(|game| (*game, None, disks.as_slice()))
        .collect();
    env.import_mame_disk_dat("Test System (MAME DVD CHD)", &machines)
        .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let chd_path = system_directory.join(file_game).join("dvddisk.chd");
    let link_target = PathBuf::from(format!("../{file_game}/dvddisk.chd"));
    let mut folders = games.to_vec();
    folders.sort_unstable();
    for folder in &folders {
        std::fs::create_dir_all(system_directory.join(folder)).unwrap();
    }
    std::fs::copy(&source, &chd_path).unwrap();
    let link_paths: Vec<PathBuf> = folders
        .iter()
        .filter(|folder| **folder != file_game)
        .map(|folder| system_directory.join(folder).join("dvddisk.chd"))
        .collect();
    for link_path in &link_paths {
        std::os::unix::fs::symlink(&link_target, link_path).unwrap();
    }

    env.run(&[
        "import-roms",
        "-u",
        "first",
        system_directory.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let layout = format!("DAT order {games:?}, file in \"{file_game}\"");
    let contents = std::fs::read(&source).unwrap();
    assert!(
        chd_path.is_file() && !chd_path.is_symlink(),
        "the file is not at its place: {layout}"
    );
    assert_eq!(std::fs::read(&chd_path).unwrap(), contents);
    for link_path in &link_paths {
        assert_eq!(
            std::fs::read_link(link_path).ok().as_ref(),
            Some(&link_target),
            "\"{}\" is not the symlink it was: {layout}",
            link_path.display()
        );
    }
    let romfiles = env.romfiles().await;
    assert!(!romfiles.is_empty(), "nothing imported: {layout}");
    for romfile in &romfiles {
        assert_eq!(
            std::fs::read(env.romfile_path(romfile)).ok().as_ref(),
            Some(&contents),
            "\"{}\" does not lead to the file: {layout}",
            romfile.path
        );
    }
}

/// `fixture`, the CHD of a Redump game that a software list's DAT also lists as
/// the disk `disk` of its game `xgame`, imported into the software list: the
/// environment, the software list and the Redump system.
async fn import_redump_chd_as_disk(
    fixture: &str,
    disk: &str,
) -> (crate::test_support::TestEnv, System, System) {
    let mut env = crate::test_support::TestEnv::with_dat("Test System (20200721).dat").await;
    let sha1 = crate::test_support::chd_sha1(&env.fixture_source(fixture)).await;
    env.import_game_disk_dat(
        "Test System (Software List)",
        &[("xgame", None, &[(disk, &sha1)])],
    )
    .await;
    let (mut softlists, mut redumps): (Vec<System>, Vec<System>) =
        find_systems(&mut env.connection)
            .await
            .into_iter()
            .partition(|system| system.name == "Test System (Software List)");
    let (softlist, redump) = (softlists.remove(0), redumps.remove(0));
    assert!(softlists.is_empty() && redumps.is_empty());
    let copy = env.fixture(fixture).await;
    env.run(&["import-roms", "-s", &softlist.name, copy.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(env.romfiles_of(&softlist).await.len(), 1);
    (env, softlist, redump)
}

/// The CIA with its original TMD, and its sole content as a loose file.
/// Clear content zero in the presence bitmap after extracting its bytes.
async fn cia_with_separate_content(env: &crate::test_support::TestEnv) -> (PathBuf, PathBuf) {
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let content = cia::extract_files_from_cia(&env.progress_bar, &cia, &env.tmp_directory)
        .await
        .unwrap()
        .remove(0);
    let mut bytes = std::fs::read(&cia).unwrap();
    bytes[0x20] &= !0x80;
    std::fs::write(&cia, bytes).unwrap();
    (cia, content)
}

/// Packs the GDI set whose sheet is `gdi_path` into a CHD named `name` in
/// `<tmp>/chd`, and returns its path.
async fn gdi_chd(env: &crate::test_support::TestEnv, gdi_path: &Path, name: &str) -> PathBuf {
    use crate::gdi::{AsGdi, parse_gdi_track_names};

    let folder = gdi_path.parent().unwrap();
    let track_romfiles = parse_gdi_track_names(gdi_path)
        .unwrap()
        .iter()
        .map(|track| CommonRomfile::from_path(&folder.join(track)).unwrap())
        .collect();
    let chd_directory = env.tmp_directory.join("chd");
    std::fs::create_dir_all(&chd_directory).unwrap();
    CommonRomfile::from_path(&gdi_path)
        .unwrap()
        .as_gdi(track_romfiles)
        .unwrap()
        .to_chd_named(&env.progress_bar, &chd_directory, name, &[], &None, None)
        .await
        .unwrap()
        .romfile
        .path
}

/// The files of a GDI set made from `seed`, the sheet first, whose tracks only a
/// GDI extraction of its CHD gives back: track 1 runs right up to track 2, so
/// that a CUE/BIN one gives its last sectors to track 2.
fn gdi_only_set(seed: u8) -> [(&'static str, Vec<u8>); 4] {
    use crate::test_support::synthetic_bytes;

    [
        (
            "disc.gdi",
            b"3\n1 0 4 2048 track01.iso 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2048 track03.iso 0\n"
                .to_vec(),
        ),
        ("track01.iso", synthetic_bytes(450 * 2048, seed, 1)),
        ("track02.raw", synthetic_bytes(16 * 2352, seed, 2)),
        ("track03.iso", synthetic_bytes(16 * 2048, seed, 3)),
    ]
}

/// Packs `files`, a [`gdi_only_set`], into the CHD `<tmp>/chd/<name>.chd`, and
/// returns its path.
async fn gdi_only_chd(
    env: &crate::test_support::TestEnv,
    files: &[(&str, Vec<u8>)],
    name: &str,
) -> PathBuf {
    let folder = env.tmp_directory.join("sets").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    for (file_name, bytes) in files {
        std::fs::write(folder.join(file_name), bytes).unwrap();
    }
    gdi_chd(env, &folder.join("disc.gdi"), name).await
}

/// Two GDI games whose sheets, audio tracks and `IP.BIN` are alike, so that
/// only their data tracks tell them apart.
fn gdi_games_sharing_tracks() -> [crate::test_support::SyntheticGdiSpec<'static>; 2] {
    [("Game A", 11), ("Game B", 22)].map(|(game_name, seed)| {
        crate::test_support::SyntheticGdiSpec {
            game_name,
            companion_name: Some("IP.BIN"),
            seed,
            shared_audio_seed: Some(99),
            shared_companion_seed: Some(77),
            ..Default::default()
        }
    })
}

/// Imports with `flags` the ZIP of "Game A", a GDI set, which also holds a file the DAT does not
/// list, over a library that has `track01` at its track 1's place, not imported. Returns that
/// path, the set's folder it was made from, the ZIP and what was printed.
async fn import_gdi_zip_onto(
    env: &mut crate::test_support::TestEnv,
    flags: &[&str],
    track01: impl Fn(&Path) -> Vec<u8>,
) -> (PathBuf, PathBuf, PathBuf, String) {
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let game = &set.games[0];
    let mut files: Vec<(String, Vec<u8>)> = file_names(&game.folder)
        .into_iter()
        .map(|name| {
            let data = std::fs::read(game.folder.join(&name)).unwrap();
            (name, data)
        })
        .collect();
    files.push(("readme.txt".to_owned(), b"readme".to_vec()));
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    crate::test_support::write_zip(&game.zip_path, &entries, zip::CompressionMethod::Stored);
    let system = env.system().await;
    let path = env
        .system_directory(&system)
        .await
        .join("Game A")
        .join("track01.bin");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, track01(&game.folder)).unwrap();

    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let mut args = vec!["import-roms", "-u", "skip"];
    args.extend(flags);
    args.push(game.zip_path.to_str().unwrap());
    env.run(&args).await.unwrap();
    (
        path,
        game.folder.clone(),
        game.zip_path.clone(),
        term.contents(),
    )
}

/// A library with a DAT of `games`, into which `imported`, files by name, were imported.
async fn library_with_files(
    games: &[crate::test_support::DatGame<'_>],
    imported: &[(&str, &[u8])],
) -> crate::test_support::TestEnv {
    let mut env = crate::test_support::TestEnv::new().await;
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(
        &dat_path,
        crate::test_support::logiqx_dat("Test System", games),
    )
    .unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for (name, data) in imported {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        env.run(&["import-roms", "-u", "first", path.to_str().unwrap()])
            .await
            .unwrap();
    }
    assert_eq!(env.romfiles().await.len(), imported.len());
    env
}

/// "Game A", a GDI set put in its folder in the library by hand, not imported;
/// returns the folder it was copied from and that one.
async fn gdi_set_in_library(env: &mut crate::test_support::TestEnv) -> (PathBuf, PathBuf) {
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let game_directory = env.system_directory(&system).await.join("Game A");
    std::fs::create_dir_all(&game_directory).unwrap();
    let folder = set.games[0].folder.clone();
    for file_name in file_names(&folder) {
        std::fs::copy(folder.join(&file_name), game_directory.join(&file_name)).unwrap();
    }
    (folder, game_directory)
}

/// Puts the data tracks of `folder`, a GDI set's, in `game_directory` under
/// each other's names.
fn swap_data_tracks(folder: &Path, game_directory: &Path) {
    std::fs::copy(
        folder.join("track03.bin"),
        game_directory.join("track01.bin"),
    )
    .unwrap();
    std::fs::copy(
        folder.join("track01.bin"),
        game_directory.join("track03.bin"),
    )
    .unwrap();
}

/// Checks that the tracks [`swap_data_tracks`] put in `game_directory` are
/// still there, each with its bytes.
fn assert_data_tracks_swapped(folder: &Path, game_directory: &Path) {
    for (name, content_name) in [
        ("track01.bin", "track03.bin"),
        ("track03.bin", "track01.bin"),
    ] {
        assert!(
            std::fs::read(game_directory.join(name)).ok()
                == std::fs::read(folder.join(content_name)).ok(),
            "{name} is gone or was replaced"
        );
    }
}

/// "Game A", a GDI set both "Dreamcast One" and "Dreamcast Two" list, imported
/// into the first; returns its folder in the library too.
async fn gdi_game_of_two_systems() -> (crate::test_support::TestEnv, PathBuf) {
    let mut env = crate::test_support::TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Dreamcast One", &gdi_games_sharing_tracks()[..1]);
    let other_dat_path = env.tmp_directory.join("Dreamcast Two.dat");
    let dat = std::fs::read_to_string(&set.dat_path).unwrap();
    std::fs::write(
        &other_dat_path,
        dat.replace("Dreamcast One", "Dreamcast Two"),
    )
    .unwrap();
    for dat_path in [&set.dat_path, &other_dat_path] {
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    env.run(&[
        "import-roms",
        "-s",
        "Dreamcast One",
        set.games[0].folder.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let folder = env.rom_directory.join("Dreamcast One").join("Game A");
    assert_eq!(file_names(&folder).len(), 5);
    (env, folder)
}

/// Each romfile's path and system, all of them on disk.
async fn romfiles_on_disk(env: &mut crate::test_support::TestEnv) -> Vec<(String, Option<i64>)> {
    let romfiles = env.romfiles().await;
    for romfile in &romfiles {
        assert!(
            env.romfile_path(romfile).is_file(),
            "{} is missing",
            romfile.path
        );
    }
    romfiles
        .into_iter()
        .map(|romfile| (romfile.path, romfile.system_id))
        .collect()
}

/// Copies `folder`'s files, a GDI set's, into `<tmp>/dumps/<name>`, with a bad
/// `bad_track` if one is named, and returns its path.
fn gdi_dump(
    env: &crate::test_support::TestEnv,
    folder: &Path,
    name: &str,
    bad_track: Option<&str>,
) -> PathBuf {
    let dump = env.tmp_directory.join("dumps").join(name);
    std::fs::create_dir_all(&dump).unwrap();
    for file_name in file_names(folder) {
        std::fs::copy(folder.join(&file_name), dump.join(&file_name)).unwrap();
    }
    if let Some(bad_track) = bad_track {
        std::fs::write(dump.join(bad_track), b"bad dump").unwrap();
    }
    dump
}

fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
