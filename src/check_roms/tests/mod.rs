use super::*;
use crate::create_dats::create_dat;
use crate::database::{
    find_games_by_system_id, find_roms_with_romfile_by_system_id,
    find_roms_without_romfile_by_size_and_sha1, update_rom_romfile,
};
use crate::model::Completion;
use crate::test_support::{
    GameRoms, GdiGameInChd, SyntheticGdiSpec, TestEnv, chd_sha1, synthetic_bytes,
};
use crate::util::compute_system_completion;
use ::test_support::switch;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// A library of one loose file a game, named `<name>.rom`.
async fn library(names: &[&str]) -> TestEnv {
    let mut env = TestEnv::new().await;
    let files: Vec<String> = names.iter().map(|name| format!("{name}.rom")).collect();
    let roms: Vec<[(&str, &[u8]); 1]> = files
        .iter()
        .map(|file| [(file.as_str(), file.as_bytes())])
        .collect();
    let games: Vec<GameRoms<'_>> = names
        .iter()
        .zip(&roms)
        .map(|(name, roms)| (*name, roms.as_slice()))
        .collect();
    env.import_games_dat("Test System", "1", &games).await;
    for file in &files {
        let path = env.tmp_directory.join(file);
        std::fs::write(&path, file).unwrap();
        env.import_roms(&[&path]).await;
    }
    env
}

/// Where the file of the game `name` is by its row.
async fn path_of(env: &mut TestEnv, name: &str) -> PathBuf {
    let romfiles = env.romfiles().await;
    let file = format!("{name}.rom");
    let romfile = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with(&file));
    env.romfile_path(romfile.unwrap())
}

async fn checked(env: &mut TestEnv, args: &[&str]) -> report::Report {
    let matches = subcommand().get_matches_from([&["check-roms", "-a"], args].concat());
    check(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap()
}

mod test_arcade_unsafe_unclaimed_member_fails;
mod test_arcade_warns_unregistered_member;
mod test_chd_parents_parent_truncated;
mod test_check_by_name;
mod test_cia;
mod test_cia_damaged;
mod test_cia_equal_contents;
mod test_cia_listed_as_file;
mod test_cia_listed_with_contents;
mod test_cia_missing_content;
mod test_cia_renamed_contents;
mod test_cia_weakly_listed_content;
mod test_cso;
mod test_gdi_chd;
mod test_gdi_chd_and_disk;
mod test_gdi_chd_corrupt_sheet;
mod test_gdi_chd_corrupt_sheet_unsorted_tracks;
mod test_gdi_chd_damaged_hunk;
mod test_gdi_chd_from_cue_bin;
mod test_gdi_chd_sheet_with_fewer_tracks;
mod test_gdi_chd_sheet_with_swapped_tracks;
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
mod test_multiple_tracks_chd_missing_track;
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
mod test_per_system_rom_directory_new;
mod test_per_system_rom_directory_outside;
mod test_per_system_rom_directory_unreachable;
mod test_replace_damaged_file;
mod test_rvz;
mod test_sevenzip;
mod test_sevenzip_with_header;
mod test_unsafe_archive_member_path_fails;
mod test_wua;
mod test_wua_without_its_update;
mod test_wux;
mod test_zip;
mod test_zso;

/// A CIA of `contents`, each a multiple of 16 bytes, their IDs counted from
/// zero, and its TMD as a DAT lists it, its certificates appended.
fn synthetic_cia(contents: &[&[u8]]) -> (Vec<u8>, Vec<u8>) {
    let mut header = vec![0; 0x2020];
    let mut records = Vec::new();
    for (index, content) in contents.iter().enumerate() {
        header[0x20 + index / 8] |= 0x80 >> (index % 8);
        records.extend((index as u32).to_be_bytes());
        records.extend((index as u16).to_be_bytes());
        records.extend([0; 2]);
        records.extend((content.len() as u64).to_be_bytes());
        records.extend(Sha256::digest(content));
    }
    // the one group used counts and hashes the records, the header the groups
    let mut groups = vec![0; 2];
    groups.extend((contents.len() as u16).to_be_bytes());
    groups.extend(Sha256::digest(&records));
    groups.resize(64 * 0x24, 0);
    let mut tmd = 0x0001_0004u32.to_be_bytes().to_vec();
    tmd.resize(0x1E4, 0);
    tmd[0x180] = 1;
    tmd.extend(Sha256::digest(&groups));
    tmd.extend(groups);
    tmd.extend(records);

    let certs = synthetic_bytes(0xA00, 1, 1);
    let ticket = synthetic_bytes(0x350, 2, 1);
    let contents = contents.concat();
    header[..4].copy_from_slice(&0x2020u32.to_le_bytes());
    header[0x08..0x0C].copy_from_slice(&(certs.len() as u32).to_le_bytes());
    header[0x0C..0x10].copy_from_slice(&(ticket.len() as u32).to_le_bytes());
    header[0x10..0x14].copy_from_slice(&(tmd.len() as u32).to_le_bytes());
    header[0x18..0x20].copy_from_slice(&(contents.len() as u64).to_le_bytes());
    let mut cia = header;
    for section in [&certs, &ticket, &tmd, &contents] {
        cia.resize(cia.len().next_multiple_of(64), 0);
        cia.extend(section);
    }
    (cia, [&tmd[..], &certs[0x700..], &certs[..0x400]].concat())
}

/// A library of the game `Title`, whose DAT lists `roms`, with the CIA imported.
async fn library_with_cia(roms: &[(&str, &[u8])], cia: &[u8]) -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "1", &[("Title", roms)])
        .await;
    let path = env.tmp_directory.join("Title.cia");
    std::fs::write(&path, cia).unwrap();
    env.import_roms(&[&path]).await;
    env
}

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
    let other = find_roms_without_romfile_by_size_and_sha1(
        &mut env.connection,
        0,
        &other_sha1,
        None,
        &[],
        None,
    )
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

/// The only game of the library, a GDI set of three tracks from `seed` in a CHD,
/// its sheet loose.
pub async fn gdi_chd_with_sheet(env: &mut TestEnv, game_name: &str, seed: u8) -> GdiGameInChd {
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

/// As [`gdi_chd_with_sheet`], of the GDI set `spec` describes.
pub async fn gdi_chd_with_sheet_of(env: &mut TestEnv, spec: SyntheticGdiSpec<'_>) -> GdiGameInChd {
    let game_name = spec.game_name;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &[spec]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.store_gdi_game_in_chd(&set.games[0].folder, game_name)
        .await
}

/// Checks that check-roms trashed the sheet of `game` and kept its CHD.
pub async fn assert_only_sheet_trashed(env: &mut TestEnv, game: &GdiGameInChd) {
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
mod test_failed_move;
#[cfg(feature = "mcp")]
mod test_interrupted;
#[cfg(unix)]
mod test_missing_loose_files;
mod test_report_only;
mod test_strict;
