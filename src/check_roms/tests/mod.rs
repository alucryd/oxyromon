use crate::common::{CommonRomfile, FromPath};
use crate::create_dats::create_dat;
use crate::database::{
    create_romfile, find_games_by_system_id, find_roms_by_game_id_no_parents,
    find_roms_with_romfile_by_system_id, find_roms_without_romfile_by_size_and_sha1,
    update_rom_romfile,
};
use crate::gdi::{AsGdi, parse_gdi_track_names};
use crate::model::{Completion, RomfileType};
use crate::test_support::{SyntheticGdiSpec, TestEnv, chd_sha1};
use crate::util::compute_system_completion;
use ::test_support::switch;
use std::path::{Path, PathBuf};

mod test_arcade_unsafe_unclaimed_member_fails;
mod test_arcade_warns_unregistered_member;
mod test_chd_parents_parent_truncated;
mod test_check_by_name;
mod test_cso;
mod test_gdi_chd_and_disk;
mod test_gdi_chd_corrupt_sheet;
mod test_gdi_chd_corrupt_sheet_unsorted_tracks;
mod test_gdi_chd_sheet_with_fewer_tracks;
mod test_gdi_chd_truncated;
mod test_iso_chd;
mod test_mame_chd;
mod test_mame_chd_corrupt;
mod test_mame_chd_corrupt_beside_missing_disk;
#[cfg(unix)]
mod test_mame_chd_dangling_symlink;
mod test_mame_chd_delta_clone_corrupt;
mod test_mame_chd_delta_image_and_stale_disk;
mod test_mame_chd_delta_parent_copy_empty;
mod test_mame_chd_delta_parent_copy_missing;
mod test_mame_chd_delta_parent_missing;
mod test_mame_chd_delta_parent_same_folder;
mod test_mame_chd_delta_parent_split;
mod test_mame_chd_delta_parent_truncated;
mod test_mame_chd_delta_stale;
#[cfg(unix)]
mod test_mame_chd_delta_stray_symlink;
mod test_mame_chd_image_and_disk;
mod test_mame_chd_image_and_disk_corrupt;
mod test_mame_chd_image_and_stale_disk;
mod test_mame_chd_image_and_stale_disk_of_other_system;
mod test_mame_chd_linked_to_incomplete_game;
mod test_mame_chd_linked_to_two_disks;
mod test_mame_chd_linked_to_unselected_game;
mod test_mame_chd_metadata_corrupt;
mod test_mame_chd_missing;
#[cfg(unix)]
mod test_mame_chd_symlink_loop;
mod test_mame_chd_tracks_and_disk;
mod test_mame_chd_truncated;
mod test_mame_chd_uncompressed;
mod test_mame_chd_unlinked_in_other_system;
#[cfg(unix)]
mod test_mame_chd_unreadable;
mod test_mame_chd_wrong_sha1;
mod test_merged_crc_collision_and_single_game;
mod test_missing_same_crc_clone_member_fails;
mod test_multiple_tracks_chd;
mod test_multiple_tracks_ore;
mod test_non_arcade_rejects_extra_duplicate_member;
mod test_nup;
mod test_nup_corrupt_inside;
mod test_nup_uppercase_corrupt_inside;
mod test_nus;
mod test_ore;
mod test_original;
mod test_original_crc_mismatch;
mod test_original_size_mismatch;
mod test_original_with_header;
mod test_per_system_rom_directory_inside;
mod test_per_system_rom_directory_outside;
mod test_per_system_rom_directory_unreachable;
mod test_rvz;
mod test_sevenzip;
mod test_sevenzip_with_header;
mod test_unsafe_archive_member_path_fails;
mod test_wua;
mod test_wua_without_its_update;
mod test_wux;
mod test_zip;
mod test_zso;

fn raw_image(seed: u8, hunks: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(hunks * 4096);
    for hunk in 0..hunks {
        for offset in 0..4096 {
            data.push(
                seed.wrapping_add(hunk as u8)
                    .wrapping_add((offset / 64) as u8),
            );
        }
    }
    data
}

/// A hard disk CHD and a delta CHD of it in the temporary directory, as
/// `(parent, child)`: the child differs in one hunk and reads the others from
/// the parent, so it cannot be read without it.
async fn create_parent_and_delta_hd(env: &TestEnv) -> (PathBuf, PathBuf) {
    let zlib = [u32::from_be_bytes(*b"zlib"), 0, 0, 0];

    let parent_raw = env.tmp_directory.join("parent.raw");
    let child_raw = env.tmp_directory.join("child.raw");
    let parent_data = raw_image(0x10, 4);
    let mut child_data = parent_data.clone();
    child_data[4096..4096 + 64].fill(0xFE);
    tokio::fs::write(&parent_raw, &parent_data).await.unwrap();
    tokio::fs::write(&child_raw, &child_data).await.unwrap();

    let parent_chd = env.tmp_directory.join("parent.chd");
    let child_chd = env.tmp_directory.join("child.chd");
    chd_rs::create_hd(
        &parent_raw,
        &parent_chd,
        512,
        4096,
        zlib,
        None,
        None,
        &mut |_| {},
    )
    .unwrap();
    let mut opened_parent = chd_rs::Chd::open(&parent_chd).unwrap();
    chd_rs::create_hd(
        &child_raw,
        &child_chd,
        512,
        4096,
        zlib,
        Some(&mut opened_parent),
        None,
        &mut |_| {},
    )
    .unwrap();
    (parent_chd, child_chd)
}

/// How a test's MAME DAT lists the CHDs of [`create_parent_and_delta_hd`].
pub enum DeltaSet {
    /// A split set: `parentdisk` of `parent`, and `clonedisk` of its clone `clone`.
    Split,
    /// Both disks of `parent`, as `parent` and `child`.
    OneMachine,
}

/// A test environment holding the CHDs of [`create_parent_and_delta_hd`],
/// listed in a MAME DAT as `set` says and imported, the parent's only when
/// `with_parent`, and where an arcade system puts them, as `(parent, child)`.
pub async fn import_parent_and_delta_hd(
    set: DeltaSet,
    with_parent: bool,
) -> (TestEnv, PathBuf, PathBuf) {
    let mut env = TestEnv::new().await;
    let (parent_chd, child_chd) = create_parent_and_delta_hd(&env).await;
    let parent_sha1 = chd_sha1(&parent_chd).await;
    let child_sha1 = chd_sha1(&child_chd).await;
    let (parent, child) = match set {
        DeltaSet::Split => {
            env.import_mame_disk_dat(
                "Test System (MAME)",
                &[
                    ("parent", None, &[("parentdisk", &parent_sha1)]),
                    ("clone", Some("parent"), &[("clonedisk", &child_sha1)]),
                ],
            )
            .await;
            (("parent", "parentdisk"), ("clone", "clonedisk"))
        }
        DeltaSet::OneMachine => {
            env.import_mame_disk_dat(
                "Test System (MAME)",
                &[(
                    "parent",
                    None,
                    &[("parent", &parent_sha1), ("child", &child_sha1)],
                )],
            )
            .await;
            (("parent", "parent"), ("parent", "child"))
        }
    };
    if with_parent {
        env.import_roms(&[&parent_chd, &child_chd]).await;
    } else {
        env.import_roms(&[&child_chd]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let [parent_path, child_path] =
        [parent, child].map(|(game, disk)| system_directory.join(game).join(format!("{disk}.chd")));
    (env, parent_path, child_path)
}

/// Checks `gamea` alone, with `args`, once the CHD of `gameb`'s `cdrom` is
/// linked to `gamea`'s `cdrom` too, as an import that saved both disks to the
/// same file left it: the CHD stays `gameb`'s. `gameb` also lists
/// `missing_disks`, none of them imported, and has `completion`.
pub async fn check_gamea_linked_to_gameb_chd(
    missing_disks: &[(&str, &str)],
    completion: Completion,
    args: &[&str],
) {
    // given
    let mut env = TestEnv::new().await;
    let held = "Test Game (USA, Europe) (ISO).chd";
    let held_sha1 = chd_sha1(&env.fixture_source(held)).await;
    let other_sha1 =
        chd_sha1(&env.fixture_source("Test Game (USA, Europe) (Single Track).chd")).await;
    let mut gameb_disks = vec![("cdrom", held_sha1.as_str())];
    gameb_disks.extend(missing_disks);
    env.import_game_disk_dat(
        "Test System (Software List)",
        &[
            ("gamea", None, &[("cdrom", &other_sha1)]),
            ("gameb", None, &gameb_disks),
        ],
    )
    .await;
    let chd_path = env.fixture(held).await;
    env.import_roms(&[&chd_path]).await;
    let romfile = env.single_romfile().await;
    let other = find_roms_without_romfile_by_size_and_sha1(&mut env.connection, 0, &other_sha1)
        .await
        .remove(0);
    update_rom_romfile(&mut env.connection, other.id, Some(romfile.id)).await;
    let system = env.system().await;
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    let completion = completion as i64;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let completions: Vec<(&str, i64)> = games
        .iter()
        .map(|game| (game.name.as_str(), game.completion))
        .collect();
    assert_eq!(
        completions,
        [("gamea", Completion::Full as i64), ("gameb", completion)]
    );

    // when
    env.run(args).await.unwrap();

    // then the CHD stays where it is, still the disk of the game that was not
    // checked, and the disk of the one that was is missing
    assert!(env.romfile_path(&romfile).is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let completions: Vec<(&str, i64)> = games
        .iter()
        .map(|game| (game.name.as_str(), game.completion))
        .collect();
    assert_eq!(
        completions,
        [("gamea", Completion::None as i64), ("gameb", completion)]
    );
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    assert_eq!(roms[0].game_id, games[1].id);
    assert_eq!(roms[0].romfile_id, Some(romfile.id));
}

/// Imports `Test System (20200721).dat` as `version`, its `game` listing a
/// `<disk>` named `disk`, of the CHD SHA-1 `sha1`, beside its image.
pub async fn import_image_and_disk_dat(
    env: &mut TestEnv,
    version: &str,
    game: &str,
    disk: &str,
    sha1: &str,
) {
    let xml = std::fs::read_to_string(env.fixture_source("Test System (20200721).dat")).unwrap();
    let start = xml.find(&format!("<game name=\"{game}\"")).unwrap();
    let end = start + xml[start..].find("</game>").unwrap();
    let xml = format!(
        "{}\t<disk name=\"{disk}\" sha1=\"{sha1}\" status=\"verified\" />\n\t{}",
        &xml[..end],
        &xml[end..]
    )
    .replace("20200721", version);
    let path = env
        .tmp_directory
        .join(format!("Test System ({version}).dat"));
    std::fs::write(&path, xml).unwrap();
    env.run(&["import-dats", path.to_str().unwrap()])
        .await
        .unwrap();
}

/// A test environment whose system lists `game` with a `<disk>` named `disk`
/// beside its image, and the CHD `fixture`, which holds both, imported as the
/// disk, then as the image by an import of the system's folder: one file,
/// linked to both, whose path is returned too.
pub async fn import_chd_as_image_and_disk(
    game: &str,
    disk: &str,
    fixture: &str,
) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let sha1 = chd_sha1(&env.fixture_source(fixture)).await;
    import_image_and_disk_dat(&mut env, "20200721", game, disk, &sha1).await;
    let chd_path = env.fixture(fixture).await;
    env.import_roms(&[&chd_path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.run(&["import-roms", "-f", system_directory.to_str().unwrap()])
        .await
        .unwrap();
    let romfile = env.single_romfile().await;
    let roms = env.roms_with_romfiles(&system).await;
    assert!(roms.iter().any(|rom| rom.disk) && roms.iter().any(|rom| !rom.disk));
    assert!(roms.iter().all(|rom| rom.romfile_id == Some(romfile.id)));
    let path = env.romfile_path(&romfile);
    (env, path)
}

/// The completion of the game `name`, and the names of the ROMs of its system
/// that have a file.
pub async fn completion_and_linked_roms(env: &mut TestEnv, name: &str) -> (i64, Vec<String>) {
    let system = env.system().await;
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == name)
        .unwrap();
    let mut names: Vec<String> = env
        .roms_with_romfiles(&system)
        .await
        .into_iter()
        .map(|rom| rom.name)
        .collect();
    names.sort();
    (game.completion, names)
}

/// Flips the one byte of data the DVD metadata of the CHD at `path` holds,
/// which its overall SHA-1 covers and its raw one does not: past the 16 bytes
/// its entry starts with, at the offset byte 48 of the CHD's header gives.
pub async fn damage_dvd_metadata(path: &Path) {
    let mut data = tokio::fs::read(path).await.unwrap();
    let metadata_offset = u64::from_be_bytes(data[48..56].try_into().unwrap()) as usize;
    data[metadata_offset + 16] ^= 0xFF;
    tokio::fs::write(path, &data).await.unwrap();
}

/// An uncompressed hard disk CHD in the temporary directory.
pub async fn create_uncompressed_hd(env: &TestEnv) -> PathBuf {
    let raw_path = env.tmp_directory.join("uncompressed.raw");
    let chd_path = env.tmp_directory.join("uncompressed.chd");
    let raw_data = vec![0xABu8; 4096 * 4];
    tokio::fs::write(&raw_path, &raw_data).await.unwrap();
    // [0; 4] leaves all four codec slots empty (uncompressed), matching chdman
    chd_rs::create_hd(
        &raw_path,
        &chd_path,
        512,
        4096,
        [0u32; 4],
        None,
        None,
        &mut |_| {},
    )
    .unwrap();
    chd_path
}

/// A DAT made from `bytes` as the NUP `file_name`, imported, then the NUP imported and
/// checked: whether it stayed out of the trash.
pub async fn check_nup(file_name: &str, bytes: Vec<u8>) -> bool {
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let path = system_directory.join(file_name);
    std::fs::write(&path, bytes).unwrap();
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &system_directory,
        Some(&env.tmp_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
        || Ok(switch::keys()),
    )
    .await
    .unwrap();
    let dat = env.tmp_directory.join("Test System (42).dat");
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&path]).await;

    env.run(&["check-roms", "-a"]).await.unwrap();

    !env.single_romfile().await.path.contains("/Trash/")
}

/// A GDI game's CHD and loose sheet in the library, and their romfile ids.
pub struct GdiChdWithSheet {
    pub gdi_path: PathBuf,
    pub chd_path: PathBuf,
    pub gdi_romfile_id: i64,
    pub chd_romfile_id: i64,
}

/// The GDI game [`gdi_chd_with_sheet_of`] makes of three tracks from `seed`.
pub async fn gdi_chd_with_sheet(env: &mut TestEnv, game_name: &str, seed: u8) -> GdiChdWithSheet {
    gdi_chd_with_sheet_of(
        env,
        SyntheticGdiSpec {
            game_name,
            seed,
            ..Default::default()
        },
    )
    .await
}

/// The GDI game `spec` describes, packed in a CHD with its sheet loose in its
/// folder, both linked to their ROMs and the game's completion computed.
pub async fn gdi_chd_with_sheet_of(
    env: &mut TestEnv,
    spec: SyntheticGdiSpec<'_>,
) -> GdiChdWithSheet {
    let game_name = spec.game_name;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &[spec]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let game = &find_games_by_system_id(&mut env.connection, system.id).await[0];
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;

    let folder = &set.games[0].folder;
    let gdi_path = system_directory.join(game_name).join("disc.gdi");
    std::fs::create_dir_all(gdi_path.parent().unwrap()).unwrap();
    std::fs::copy(folder.join("disc.gdi"), &gdi_path).unwrap();
    let gdi_stored_path = env.stored_path(&gdi_path);
    let gdi_romfile_id = create_romfile(
        &mut env.connection,
        &gdi_stored_path,
        gdi_path.metadata().unwrap().len(),
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();

    let track_romfiles = parse_gdi_track_names(&gdi_path)
        .unwrap()
        .iter()
        .map(|name| CommonRomfile::from_path(&folder.join(name)).unwrap())
        .collect();
    CommonRomfile::from_path(&folder.join("disc.gdi"))
        .unwrap()
        .as_gdi(track_romfiles)
        .unwrap()
        .to_chd_named(
            &env.progress_bar,
            &system_directory,
            game_name,
            &[],
            &None,
            None,
        )
        .await
        .unwrap();
    let chd_path = system_directory.join(format!("{game_name}.chd"));
    let chd_stored_path = env.stored_path(&chd_path);
    let chd_romfile_id = create_romfile(
        &mut env.connection,
        &chd_stored_path,
        chd_path.metadata().unwrap().len(),
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    for rom in &roms {
        let romfile_id = if rom.name == "disc.gdi" {
            gdi_romfile_id
        } else {
            chd_romfile_id
        };
        update_rom_romfile(&mut env.connection, rom.id, Some(romfile_id)).await;
    }
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();

    GdiChdWithSheet {
        gdi_path,
        chd_path,
        gdi_romfile_id,
        chd_romfile_id,
    }
}

/// Checks that check-roms trashed the sheet of `game` and kept its CHD.
pub async fn assert_only_sheet_trashed(env: &mut TestEnv, game: &GdiChdWithSheet) {
    let romfiles = env.romfiles().await;
    let gdi_romfile = romfiles
        .iter()
        .find(|rf| rf.id == game.gdi_romfile_id)
        .unwrap();
    let chd_romfile = romfiles
        .iter()
        .find(|rf| rf.id == game.chd_romfile_id)
        .unwrap();
    assert!(gdi_romfile.path.contains("/Trash/"), "{}", gdi_romfile.path);
    assert!(
        !chd_romfile.path.contains("/Trash/"),
        "{}",
        chd_romfile.path
    );
    assert!(game.chd_path.is_file());
}
