use super::alloy::is_recipe;
use super::archive;
use super::archive::{
    ArchiveCompression, ArchiveHashCache, ArchiveRomfile, AsArchive, ToArchive,
    parse_archive_entries, resolve_rom_entry_cached, rom_entry, type_of as archive_type_of,
};
use super::chd::{ChdRomfile, ChdType, ToChd, ToRdsk, ToRiff};
use super::common::Patch;
use super::common::*;
use super::config::*;
use super::convert_roms::{extract_game, extract_gdi_chd};
use super::crc32::Crc32;
use super::database::*;
use super::gdi::*;
use super::import_keys::load_3ds_generic_ticket;
use super::mimetype::*;
use super::model::*;
use super::nsz::{AsNsp, AsNsz, ToNsp, ToNsz};
use super::ore::{AsOre, by_ore, export_ore, ore_to_files};
use super::progress::*;
use super::prompt::*;
use super::rvz::{AsRvz, RvzCompressionAlgorithm, ToRvz};
use super::transcode::*;
use super::util::*;
use super::wbfs::ToWbfs;
use super::wux::{
    AsWua, AsWud, AsWux, ToNus, ToWua, ToWux, add_stored_ticket, disc_to_wud, is_nus_title,
    is_tmd_name, to_plain_wua, write_missing_h3,
};
use super::xdelta::AsXdelta;
use super::xps::AsXps;
use super::xso::{AsXso, ToXso, XsoType};
use anyhow::{Context, Result, bail};
use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use digest::Digest;
use indexmap::map::IndexMap;
use indicatif::ProgressBar;
use md5::Md5;
use rayon::prelude::*;
use sha1::Sha1;
use sqlx::sqlite::SqliteConnection;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::mem::drop;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tempfile::{TempDir, TempPath};
use tokio::sync::OnceCell;

#[cfg(feature = "server")]
pub(crate) mod command;

const ALL_FORMATS: &[&str] = &[
    "ORIGINAL", "7Z", "CHD", "CIA", "CSO", "GDI", "ISO", "NONPDRM", "NSZ", "NUS", "ORE", "PSV",
    "RVZ", "WBFS", "WUA", "WUX", "ZIP", "ZSO",
];
const ARCADE_FORMATS: &[&str] = &["ORIGINAL", "ZIP"];
/// The formats that hold a ROM as a plain file, which --strip-header and
/// --patch can rewrite.
const STRIP_HEADER_FORMATS: &[&str] = &["ORIGINAL", "7Z", "ZIP"];

pub fn subcommand() -> Command {
    Command::new("export-roms")
        .about("Export ROM files to common formats")
        .arg(
            Arg::new("FORMAT")
                .short('f')
                .long("format")
                .help("Set the destination format")
                .required(false)
                .num_args(1)
                .value_parser(PossibleValuesParser::new(ALL_FORMATS.iter())),
        )
        .arg(
            Arg::new("GAME")
                .short('g')
                .long("game")
                .value_name("PATTERN")
                .help("Select games by name (SQL LIKE pattern: % and _)")
                .required(false)
                .conflicts_with("GAME_EXACT")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("GAME_EXACT")
                .long("game-exact")
                .value_name("NAME")
                .help("Select games by exact case-sensitive name")
                .required(false)
                .conflicts_with("GAME")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("SYSTEM")
                .short('s')
                .long("system")
                .help(super::SYSTEM_HELP)
                .required(false)
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("DIRECTORY")
                .short('d')
                .long("directory")
                .help("Set the output directory")
                .required(true)
                .num_args(1),
        )
        .arg(
            Arg::new("1G1R")
                .short('o')
                .long("1g1r")
                .help("Export 1G1R games only")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("STRIP_HEADER")
                .long("strip-header")
                .help("Strip the DAT-declared header from exported ROMs")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("PATCH")
                .long("patch")
                .help("Apply imported patches to exported ROMs")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

/// The formats a system's ROMs can be exported to.
#[cfg(feature = "server")]
pub(crate) fn formats(system: &System) -> &'static [&'static str] {
    if system.arcade {
        ARCADE_FORMATS
    } else {
        ALL_FORMATS
    }
}

/// The format asked for, or chosen from those that ROMs can be written to with
/// these options.
fn pick_format(matches: &ArgMatches, strip_header: bool, patch: bool) -> Result<&str> {
    let formats = if strip_header || patch {
        STRIP_HEADER_FORMATS
    } else {
        ALL_FORMATS
    };
    let Some(format) = matches.get_one::<String>("FORMAT") else {
        return Ok(formats[select(formats, "Please select a format", None, None)?]);
    };
    if !formats.contains(&format.as_str()) {
        let option = if strip_header {
            "--strip-header"
        } else {
            "--patch"
        };
        bail!("{option} is only supported for ORIGINAL, ZIP and 7Z formats");
    }
    Ok(format)
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let systems = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => resolve_systems_by_name_like(connection, system_names).await?,
        None => prompt_for_systems(connection, None, false, false, false).await?,
    };
    let strip_header = matches.get_flag("STRIP_HEADER");
    let patch = matches.get_flag("PATCH");
    let format = pick_format(matches, strip_header, patch)?;

    let destination_directory =
        get_canonicalized_path(matches.get_one::<String>("DIRECTORY").unwrap()).await?;
    create_directory(progress_bar, &destination_directory, true).await?;
    ensure_not_library_folder(connection, &destination_directory).await?;
    let written_archives = RefCell::default();
    let managed_paths = OnceCell::new();

    for system in systems {
        print_header(progress_bar, &format!("Processing \"{}\"", system.name));

        if let Some(reason) = unsupported_reason(&system, format) {
            print_warning(progress_bar, &reason);
            continue;
        }

        // --patch reads the header too, to retry a BPS made for the headerless ROM
        let header = match strip_header || patch {
            true => find_header_by_system_id(connection, system.id)
                .await
                .filter(|header| header.size > 0),
            false => None,
        };
        if strip_header && header.is_none() {
            print_warning(
                progress_bar,
                &format!("System \"{}\" has no header defined, skipping", system.name),
            );
            continue;
        }
        let header_rules = match header {
            Some(header) => {
                let rules = find_rules_by_header_id(connection, header.id).await;
                Some((header, rules))
            }
            None => None,
        };
        let system_header = header_rules
            .as_ref()
            .map(|(header, rules)| (header, rules.as_slice()));
        let header_spec = system_header.filter(|_| strip_header);

        let mut games = select_games(connection, matches, system.id).await?;

        if matches.get_flag("1G1R") {
            games.retain(|game| game.sorting == Sorting::OneRegion as i64);
        }

        if games.is_empty() {
            print_no_matching_games(connection, progress_bar, matches, system.id).await;
            continue;
        }

        let (roms_by_game_id, games_by_id, romfiles_by_id) =
            load_rom_data(connection, games, false).await;

        let patches = match patch {
            true => load_patches(connection, &roms_by_game_id).await?,
            false => HashMap::new(),
        };
        // without any patch, the export is the one it would be without --patch
        let patching = match patches.is_empty() {
            true => None,
            false => Some(Patching {
                patches,
                header: system_header,
                tmp_directory: create_tmp_directory(connection).await?,
            }),
        };

        export_games(
            connection,
            progress_bar,
            &destination_directory,
            &system,
            format,
            games_by_id,
            roms_by_game_id,
            romfiles_by_id,
            header_spec,
            patching.as_ref(),
            &written_archives,
            &managed_paths,
        )
        .await?;

        print_separator(progress_bar);
    }

    Ok(())
}

/// Why `system` can't be exported to `format`, if it can't.
fn unsupported_reason(system: &System, format: &str) -> Option<String> {
    if format == "GDI" && !system.name.contains("Dreamcast") {
        return Some("GDI format is only supported for Dreamcast systems".to_owned());
    }
    if system.arcade && !ARCADE_FORMATS.contains(&format) {
        return Some(format!(
            "Only {:?} are supported for arcade systems",
            ARCADE_FORMATS
        ));
    }
    None
}

/// Export the games of `system` to `format`, with its settings. `written_archives`
/// are those of this run, every system's, and `managed_paths` the library's files,
/// looked up once a run.
#[allow(clippy::too_many_arguments)]
async fn export_games(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    system: &System,
    format: &str,
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    header_spec: Option<(&Header, &[Rule])>,
    patching: Option<&Patching<'_>>,
    written_archives: &RefCell<HashSet<PathBuf>>,
    managed_paths: &OnceCell<HashSet<PathBuf>>,
) -> Result<()> {
    match format {
        "ORIGINAL" => {
            to_original(
                connection,
                progress_bar,
                destination_directory,
                system,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                header_spec,
                patching,
            )
            .await?
        }
        "7Z" => {
            let compression = archive::get_archive_compression(
                connection,
                &archive::ArchiveType::Sevenzip,
                Some(system.id),
            )
            .await;
            let solid = get_bool(connection, "SEVENZIP_SOLID_COMPRESSION", Some(system.id)).await;
            to_archive(
                connection,
                progress_bar,
                destination_directory,
                system,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                archive::ArchiveType::Sevenzip,
                &compression,
                solid,
                header_spec,
                patching,
                written_archives,
                managed_paths,
            )
            .await?
        }
        "ZIP" => {
            let compression = archive::get_archive_compression(
                connection,
                &archive::ArchiveType::Zip,
                Some(system.id),
            )
            .await;
            to_archive(
                connection,
                progress_bar,
                destination_directory,
                system,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                archive::ArchiveType::Zip,
                &compression,
                false,
                header_spec,
                patching,
                written_archives,
                managed_paths,
            )
            .await?
        }
        "ISO" => {
            to_iso(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "CHD" => {
            let cd_compression_algorithms =
                get_list(connection, "CHD_CD_COMPRESSION_ALGORITHMS", Some(system.id)).await;
            let cd_hunk_size = get_integer(connection, "CHD_CD_HUNK_SIZE", Some(system.id)).await;
            let dvd_compression_algorithms = get_list(
                connection,
                "CHD_DVD_COMPRESSION_ALGORITHMS",
                Some(system.id),
            )
            .await;
            let dvd_hunk_size = get_integer(connection, "CHD_DVD_HUNK_SIZE", Some(system.id)).await;
            to_chd(
                connection,
                progress_bar,
                destination_directory,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                &cd_compression_algorithms,
                &cd_hunk_size,
                &dvd_compression_algorithms,
                &dvd_hunk_size,
            )
            .await?
        }
        "CSO" => {
            to_xso(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
                XsoType::Cso,
            )
            .await?
        }
        "GDI" => {
            to_gdi(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "NSZ" => {
            to_nsz(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "ORE" => {
            to_ore(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "NONPDRM" => {
            to_nonpdrm(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "PSV" => {
            to_psv(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "RVZ" => {
            let compression_algorithm = RvzCompressionAlgorithm::from_str(
                &get_string(connection, "RVZ_COMPRESSION_ALGORITHM", Some(system.id))
                    .await
                    .unwrap(),
            )
            .unwrap();
            let compression_level =
                get_integer(connection, "RVZ_COMPRESSION_LEVEL", Some(system.id))
                    .await
                    .unwrap();
            let block_size = get_integer(connection, "RVZ_BLOCK_SIZE", Some(system.id))
                .await
                .unwrap();
            to_rvz(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
                &compression_algorithm,
                compression_level,
                block_size,
            )
            .await?
        }
        "WBFS" => {
            to_wbfs(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "NUS" => {
            to_nus(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "CIA" => {
            to_cia(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "WUA" => {
            to_wua(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "WUX" => {
            to_wux(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
            )
            .await?
        }
        "ZSO" => {
            to_xso(
                connection,
                progress_bar,
                destination_directory,
                roms_by_game_id,
                romfiles_by_id,
                XsoType::Zso,
            )
            .await?
        }
        _ => bail!("Not supported"),
    }
    Ok(())
}

fn archive_extension(archive_type: &archive::ArchiveType) -> &'static str {
    match archive_type {
        archive::ArchiveType::Sevenzip => SEVENZIP_EXTENSION,
        archive::ArchiveType::Zip => ZIP_EXTENSION,
    }
}

async fn collect_managed_romfile_paths(
    connection: &mut SqliteConnection,
) -> Result<HashSet<PathBuf>> {
    let romfiles = find_romfiles(connection).await;
    let mut rom_directories = RomDirectories::default();
    let mut managed_paths = HashSet::with_capacity(romfiles.len());
    for romfile in &romfiles {
        let path = rom_directories
            .resolve(connection, romfile.system_id, &romfile.path)
            .await;
        // each symlink on the way to the file, which [`StagedArchive`] would replace
        let mut link = path.clone();
        while link.is_symlink() {
            let folder = get_canonicalized_path(&link.parent().unwrap()).await?;
            link = folder.join(link.file_name().unwrap());
            // seen already, as by links that lead to each other
            if !managed_paths.insert(link.clone()) {
                break;
            }
            link = folder.join(tokio::fs::read_link(&link).await?);
        }
        let resolved = tokio::fs::canonicalize(&path).await.unwrap_or(path);
        managed_paths.insert(resolved);
    }
    Ok(managed_paths)
}

/// Stops an export to `directory` when it is a folder of the library: one that holds a
/// library file, or the file that a symlink in the library leads to, or one in a ROM
/// directory with library files further down, as some exports make folders of their own.
async fn ensure_not_library_folder(
    connection: &mut SqliteConnection,
    directory: &Path,
) -> Result<()> {
    let mut roots = HashSet::from([get_rom_directory(connection).await]);
    for system in find_systems(connection).await {
        roots.insert(get_system_rom_directory(connection, Some(system.id)).await);
    }
    let mut rom_directories = RomDirectories::default();
    let mut paths = HashSet::new();
    let mut folders = HashSet::new();
    for romfile in find_romfiles(connection).await {
        let path = rom_directories
            .resolve(connection, romfile.system_id, &romfile.path)
            .await;
        if let Some(folder) = path.parent()
            && folders.insert(folder.to_path_buf())
        {
            let in_root = |folder: &&Path| roots.iter().any(|root| folder.starts_with(root));
            let above = folder.ancestors().skip(1).take_while(in_root);
            folders.extend(above.map(Path::to_path_buf));
        }
        paths.insert(path);
    }
    let target = directory.to_path_buf();
    let is_library_folder = tokio::task::spawn_blocking(move || {
        folders.iter().any(|folder| {
            folder
                .canonicalize()
                .is_ok_and(|folder| folder == target)
                // the listing tells symlinks without a look at each of the files, which can
                // be many, on a network disk
                || folder.read_dir().is_ok_and(|entries| {
                    entries.flatten().any(|entry| {
                        let path = entry.path();
                        entry
                            .file_type()
                            .is_ok_and(|file_type| file_type.is_symlink())
                            && paths.contains(&path)
                            && path
                                .canonicalize()
                                .is_ok_and(|file| file.parent() == Some(target.as_path()))
                    })
                })
        })
    })
    .await?;
    if is_library_folder {
        bail!(
            "Refusing to overwrite managed library files in \"{}\", choose another output directory",
            directory.display()
        );
    }
    Ok(())
}

async fn ensure_not_managed_library_path(
    target_path: &Path,
    managed_paths: &HashSet<PathBuf>,
) -> Result<()> {
    let resolved = tokio::fs::canonicalize(target_path)
        .await
        .unwrap_or_else(|_| target_path.to_path_buf());
    if managed_paths.contains(&resolved) {
        bail!(
            "Refusing to overwrite managed library file \"{}\"",
            target_path.display()
        );
    }
    Ok(())
}

/// The patches `--patch` applies, by ROM id, each ROM's in import order.
struct Patching<'a> {
    patches: HashMap<i64, Vec<CommonRomfile>>,
    /// The system's DAT header, for a BPS made for the headerless ROM.
    header: Option<(&'a Header, &'a [Rule])>,
    tmp_directory: TempDir,
}

async fn load_patches(
    connection: &mut SqliteConnection,
    roms_by_game_id: &IndexMap<i64, Vec<Rom>>,
) -> Result<HashMap<i64, Vec<CommonRomfile>>> {
    let mut patches_by_rom_id = HashMap::new();
    for rom in roms_by_game_id.values().flatten() {
        let mut patches = vec![];
        for patch in find_patches_by_rom_id(connection, rom.id).await {
            let romfile = find_romfile_by_id(connection, patch.romfile_id).await;
            // an alloy's recipe builds another game, it patches none
            if is_recipe(Path::new(&romfile.path)) {
                continue;
            }
            patches.push(romfile.as_common(connection).await?);
        }
        if !patches.is_empty() {
            patches_by_rom_id.insert(rom.id, patches);
        }
    }
    Ok(patches_by_rom_id)
}

async fn apply_patch(
    progress_bar: &ProgressBar,
    patch: &CommonRomfile,
    source: &Path,
    output: &Path,
) -> Result<()> {
    match patch.clone().as_xdelta() {
        Ok(xdelta) => xdelta.patch(progress_bar, source, output).await,
        Err(_) => {
            patch
                .clone()
                .as_xps()?
                .patch(progress_bar, source, output)
                .await
        }
    }
}

/// Applies `rom`'s patches to `source` in turn, each to the previous one's
/// output, as RetroArch does with `.ips`, `.ips1`, `.ips2`. Only the first
/// patch sees the ROM as stored, so only it is retried without the header
/// when it is a BPS made for the headerless ROM. Returns the
/// patched file, in the patching tmp directory, or `None` when `rom` has no
/// patches.
async fn apply_patches(
    progress_bar: &ProgressBar,
    source: &Path,
    rom: &Rom,
    patching: &Patching<'_>,
) -> Result<Option<PathBuf>> {
    let Some(patches) = patching.patches.get(&rom.id) else {
        return Ok(None);
    };
    // removed with all it holds however the chain ends, a disc image's
    // intermediate copies included
    let scratch = TempDir::new_in(patching.tmp_directory.path())
        .context("Failed to create a patching directory")?;
    let mut current = source.to_path_buf();
    for (index, patch) in patches.iter().enumerate() {
        let output = scratch.path().join(index.to_string());
        if let Err(error) = apply_patch(progress_bar, patch, &current, &output).await {
            // a BPS records its source's CRC: one made for the headerless ROM
            // fails on the file as stored, and applies once the header is off
            let wrong_source = matches!(
                error.downcast_ref::<xps_rs::Error>(),
                Some(xps_rs::Error::WrongSource(_))
            );
            let headerless = scratch.path().join("headerless");
            match patching.header {
                Some(header) if index == 0 && wrong_source => {
                    if !write_rom_file(
                        progress_bar,
                        &current,
                        &headerless,
                        Some(header),
                        rom,
                        false,
                    )
                    .await?
                    {
                        return Err(error);
                    }
                    apply_patch(progress_bar, patch, &headerless, &output).await?;
                    std::fs::remove_file(&headerless).ok();
                    print_warning(
                        progress_bar,
                        &format!(
                            "\"{}\" applies to the headerless ROM, \"{}\" is exported without its header",
                            patch.path.file_name().unwrap().to_string_lossy(),
                            rom.name
                        ),
                    );
                }
                _ => return Err(error),
            }
        }
        if index > 0 {
            std::fs::remove_file(&current).ok();
        }
        current = output;
    }
    let patched = patching.tmp_directory.path().join(rom.id.to_string());
    std::fs::rename(&current, &patched)
        .with_context(|| format!("Failed to move \"{}\"", current.display()))?;
    Ok(Some(patched))
}

fn report_patch_failure(progress_bar: &ProgressBar, rom: &Rom, error: &anyhow::Error) {
    print_error(
        progress_bar,
        &format!("Failed to patch \"{}\", skipping it: {:#}", rom.name, error),
    );
}

/// Writes `rom` from `source` to `destination` through a `.part` file, with
/// its patches applied when patching, then its header stripped when
/// `header_spec` is given. Only an unpatched ROM is checked against the DAT.
/// False when a patch failed, which is reported.
async fn write_rom(
    progress_bar: &ProgressBar,
    source: &Path,
    destination: &Path,
    rom: &Rom,
    header_spec: Option<(&Header, &[Rule])>,
    patching: Option<&Patching<'_>>,
) -> Result<bool> {
    let patched = match patching {
        Some(patching) => match apply_patches(progress_bar, source, rom, patching).await {
            Ok(patched) => patched,
            Err(error) => {
                report_patch_failure(progress_bar, rom, &error);
                return Ok(false);
            }
        },
        None => None,
    };
    match patched {
        Some(patched) => {
            write_rom_file(progress_bar, &patched, destination, header_spec, rom, false).await?;
            std::fs::remove_file(&patched).ok();
        }
        None => {
            let verify = header_spec.is_some();
            write_rom_file(progress_bar, source, destination, header_spec, rom, verify).await?;
        }
    }
    Ok(true)
}

/// Applies `rom`'s patches, if any, to the exported file `path` in place.
/// False when one failed, which is reported, after removing `path`: no
/// unpatched file is left under a patched ROM's name. Every caller checks
/// it, as whatever refers to `path` (a cue sheet, an archive, the export's
/// collision check) must then go too.
async fn patch_file(
    progress_bar: &ProgressBar,
    path: &Path,
    rom: &Rom,
    patching: Option<&Patching<'_>>,
    managed_paths: &HashSet<PathBuf>,
) -> Result<bool> {
    let Some(patching) = patching else {
        return Ok(true);
    };
    // a disc converted onto a library file of the same name: patching it
    // would change, or on failure delete, the library's copy
    if patching.patches.contains_key(&rom.id) {
        ensure_not_managed_library_path(path, managed_paths).await?;
    }
    match apply_patches(progress_bar, path, rom, patching).await {
        Ok(None) => Ok(true),
        Ok(Some(patched)) => {
            rename_file(progress_bar, &patched, &path, true).await?;
            Ok(true)
        }
        Err(error) => {
            report_patch_failure(progress_bar, rom, &error);
            remove_file(progress_bar, &path, true).await?;
            Ok(false)
        }
    }
}

/// [`patch_file`] over a disc's tracks, `files` in the order of `roms`.
async fn patch_files(
    progress_bar: &ProgressBar,
    files: &[CommonRomfile],
    roms: &[&Rom],
    patching: Option<&Patching<'_>>,
    managed_paths: &HashSet<PathBuf>,
) -> Result<bool> {
    for (file, rom) in files.iter().zip(roms) {
        if !patch_file(progress_bar, &file.path, rom, patching, managed_paths).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// False when a patch failed, which is reported.
async fn export_stripped_original(
    progress_bar: &ProgressBar,
    source: &Path,
    destination: &Path,
    header_spec: Option<(&Header, &[Rule])>,
    patching: Option<&Patching<'_>>,
    rom: &Rom,
    managed_paths: &HashSet<PathBuf>,
) -> Result<bool> {
    ensure_not_managed_library_path(destination, managed_paths).await?;
    print_action(
        progress_bar,
        &format!("Exporting to \"{}\"", destination.display()),
    );
    write_rom(
        progress_bar,
        source,
        destination,
        rom,
        header_spec,
        patching,
    )
    .await
}

pub(crate) fn resolve_ore_extracted_path(
    extracted_files: &[CommonRomfile],
    tmp_directory: &Path,
    rom: &Rom,
    total_roms: usize,
) -> Result<PathBuf> {
    let expected = tmp_directory.join(&rom.name);
    if let Some(found) = extracted_files.iter().find(|file| file.path == expected) {
        return Ok(found.path.clone());
    }
    if total_roms == 1 && extracted_files.len() == 1 {
        return Ok(extracted_files[0].path.clone());
    }
    bail!(
        "Extracted ORE file for \"{}\" not found in \"{}\"",
        rom.name,
        tmp_directory.display()
    );
}

/// The disc or title of `rom` that `source`, a file of `extension`, holds
/// compressed, written in `directory`: a WUX's or WUA's under the ROM's name,
/// any other under the file's.
async fn decompress_disc(
    progress_bar: &ProgressBar,
    source: CommonRomfile,
    extension: &str,
    rom: &Rom,
    directory: &Path,
) -> Result<CommonRomfile> {
    let disc = match extension {
        NSZ_EXTENSION => {
            let nsz = source.as_nsz()?;
            nsz.to_nsp(progress_bar, &directory).await?.romfile
        }
        WUX_EXTENSION => {
            disc_to_wud(progress_bar, source, &directory.join(&rom.name))
                .await?
                .romfile
        }
        RVZ_EXTENSION => {
            let rvz = source.as_rvz()?;
            rvz.to_iso(progress_bar, &directory).await?.romfile
        }
        _ => {
            let xso = source.as_xso().await?;
            xso.to_iso(progress_bar, &directory).await?.romfile
        }
    };
    Ok(disc)
}

/// How [`to_archive`] packs a file: where to, and patched with what.
struct Packing<'a> {
    destination_directory: &'a PathBuf,
    archive_type: &'a archive::ArchiveType,
    compression: &'a ArchiveCompression,
    solid: bool,
    patching: Option<&'a Patching<'a>>,
    managed_paths: &'a HashSet<PathBuf>,
    /// The archives this run has put in `destination_directory`.
    written_archives: &'a RefCell<HashSet<PathBuf>>,
}

impl Packing<'_> {
    /// The archive to pack the game `game_name` in, its files as they are. It starts
    /// with what this run has put in its place, if anything: the game's own archive,
    /// copied whole, or a game of that name in another system.
    async fn stage<'a>(
        &'a self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        game_name: &'a str,
    ) -> Result<StagedArchive<'a>> {
        let staged = StagedArchive::new(connection, game_name, None, self).await?;
        let file_name = staged.file_name();
        let destination = self.destination_directory.join(&file_name);
        let is_written = self.written_archives.borrow().contains(&destination);
        if is_written {
            let staged_path = staged.archive_directory.path().join(&file_name);
            copy_file(progress_bar, &destination, &staged_path, true).await?;
        }
        Ok(staged)
    }

    /// Pack `file`, of `rom` and under `directory`, as the game `game_name`, patched
    /// first: it is left out when a patch fails, which is reported.
    async fn patch_and_pack(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        file: &CommonRomfile,
        rom: &Rom,
        directory: &Path,
        game_name: &str,
    ) -> Result<()> {
        if patch_file(
            progress_bar,
            &file.path,
            rom,
            self.patching,
            self.managed_paths,
        )
        .await?
        {
            let staged = self.stage(connection, progress_bar, game_name).await?;
            staged.pack(progress_bar, file, directory).await?;
            staged.finish(progress_bar).await?;
        }
        Ok(())
    }
}

/// A game's archive packed in a directory of its own, and put in its destination
/// only once it has all its ROMs, in the place of what is there.
struct StagedArchive<'a> {
    roms_directory: TempDir,
    archive_directory: TempDir,
    game_name: &'a str,
    header_spec: Option<(&'a Header, &'a [Rule])>,
    packing: &'a Packing<'a>,
}

impl<'a> StagedArchive<'a> {
    async fn new(
        connection: &mut SqliteConnection,
        game_name: &'a str,
        header_spec: Option<(&'a Header, &'a [Rule])>,
        packing: &'a Packing<'a>,
    ) -> Result<Self> {
        let staged = Self {
            roms_directory: create_tmp_directory(connection).await?,
            // on the same file system as the destination, for the archive to get
            // there by a rename: the temporary directory may not have the room
            archive_directory: tempfile::Builder::new()
                .prefix(".oxyromon-")
                .tempdir_in(packing.destination_directory)
                .with_context(|| {
                    format!(
                        "Failed to write to \"{}\"",
                        packing.destination_directory.display()
                    )
                })?,
            game_name,
            header_spec,
            packing,
        };
        let destination = packing.destination_directory.join(staged.file_name());
        // a symlink is replaced, not what it leads to, unless it is the library's own
        if !destination.is_symlink() || packing.managed_paths.contains(&destination) {
            ensure_not_managed_library_path(&destination, packing.managed_paths).await?;
        }
        Ok(staged)
    }

    fn file_name(&self) -> String {
        let extension = archive_extension(self.packing.archive_type);
        format!("{}.{extension}", self.game_name)
    }

    /// Add `file`, under `directory`, as it is.
    async fn pack(
        &self,
        progress_bar: &ProgressBar,
        file: &CommonRomfile,
        directory: &Path,
    ) -> Result<()> {
        file.to_archive(
            progress_bar,
            &directory,
            &self.archive_directory.path(),
            self.game_name,
            self.packing.archive_type,
            self.packing.compression,
            self.packing.solid,
        )
        .await?;
        Ok(())
    }

    /// Add the file of `rom` at `source_path` as `name`, stripped and patched. False
    /// when a patch failed, which is reported.
    async fn add(
        &self,
        progress_bar: &ProgressBar,
        source_path: &Path,
        name: &Path,
        rom: &Rom,
    ) -> Result<bool> {
        let staged_path = self.roms_directory.path().join(name);
        if !write_rom(
            progress_bar,
            source_path,
            &staged_path,
            rom,
            self.header_spec,
            self.packing.patching,
        )
        .await?
        {
            return Ok(false);
        }
        let stripped = CommonRomfile::from_path(&staged_path)?;
        self.pack(progress_bar, &stripped, self.roms_directory.path())
            .await?;
        stripped.delete(progress_bar, true).await?;
        Ok(true)
    }

    /// Put the archive in its destination.
    async fn finish(self, progress_bar: &ProgressBar) -> Result<()> {
        let file_name = self.file_name();
        let destination = self.packing.destination_directory.join(&file_name);
        rename_file(
            progress_bar,
            &self.archive_directory.path().join(&file_name),
            &destination,
            true,
        )
        .await?;
        self.packing
            .written_archives
            .borrow_mut()
            .insert(destination);
        self.archive_directory
            .close()
            .context("Failed to remove temporary export staging directory")
    }
}

/// Export `game`, whose ROMs `ores` hold, as an archive of them stripped and
/// patched.
async fn ores_to_staged_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game: &Game,
    ores: Vec<Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    header_spec: Option<(&Header, &[Rule])>,
    packing: &Packing<'_>,
) -> Result<()> {
    let staged = StagedArchive::new(connection, &game.name, header_spec, packing).await?;
    for roms in ores {
        let first_rom = roms.first().context("Missing ROM in ORE group")?;
        let ore = romfile_of(first_rom, romfiles_by_id)?
            .as_common(connection)
            .await?
            .as_ore()?;
        let tmp_directory = create_tmp_directory(connection).await?;
        let directory = tmp_directory.path();
        let extracted_files = ore_to_files(progress_bar, &ore, &roms, directory).await?;
        for rom in &roms {
            let path = resolve_ore_extracted_path(&extracted_files, directory, rom, roms.len())?;
            if !staged
                .add(progress_bar, &path, Path::new(&rom.name), rom)
                .await?
            {
                return Ok(());
            }
        }
    }
    staged.finish(progress_bar).await
}

/// Export `game`, whose `roms` are files of their own, as an archive of them
/// stripped and patched.
async fn files_to_staged_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game: &Game,
    roms: &[Rom],
    romfiles_by_id: &HashMap<i64, Romfile>,
    header_spec: Option<(&Header, &[Rule])>,
    packing: &Packing<'_>,
) -> Result<()> {
    let staged = StagedArchive::new(connection, &game.name, header_spec, packing).await?;
    for rom in roms {
        let romfile = romfile_of(rom, romfiles_by_id)?;
        let source_path = romfile.as_common(connection).await?.path;
        let file_name = source_path
            .file_name()
            .with_context(|| format!("Romfile \"{}\" has no file name", source_path.display()))?;
        if !staged
            .add(progress_bar, &source_path, Path::new(file_name), rom)
            .await?
        {
            return Ok(());
        }
    }
    staged.finish(progress_bar).await
}

fn romfile_of<'a>(rom: &Rom, romfiles_by_id: &'a HashMap<i64, Romfile>) -> Result<&'a Romfile> {
    let romfile_id = rom
        .romfile_id
        .with_context(|| format!("Missing romfile id for \"{}\"", rom.name))?;
    romfiles_by_id
        .get(&romfile_id)
        .with_context(|| format!("Missing romfile with id {romfile_id}"))
}

/// Export the game of `roms`, held in a CHD, as an archive of what it was made
/// from.
async fn chd_to_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    arcade: bool,
    games_by_id: &HashMap<i64, Game>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    roms: &[Rom],
    packing: &Packing<'_>,
) -> Result<()> {
    // an arcade game's disk is exported alone, whatever the archive beside it holds
    let roms = roms.iter().filter(|rom| {
        let path = Path::new(&romfiles_by_id[&rom.romfile_id.unwrap()].path);
        !arcade
            || !ARCHIVE_EXTENSIONS
                .iter()
                .any(|extension| has_extension(path, extension))
    });
    let Some(ChdGameRoms {
        chd_romfile: romfile,
        cue_rom,
        chd_roms: bin_roms,
        ..
    }) = or_skip_game(
        progress_bar,
        partition_chd_game_roms(roms, romfiles_by_id).and_then(ChdGameRoms::without_extra_roms),
    )
    else {
        return Ok(());
    };
    let tmp_directory = create_tmp_directory(connection).await?;
    let game = games_by_id.get(&bin_roms.first().unwrap().game_id).unwrap();
    let chd_romfile = romfile_as_chd(connection, romfile).await?;
    let directory = tmp_directory.path();
    let disc = match chd_romfile.chd_type {
        ChdType::Cd => {
            let Some(cue_rom) = cue_rom_or_skip(progress_bar, cue_rom, romfile) else {
                return Ok(());
            };
            if !has_a_track_per_rom(progress_bar, romfile, chd_romfile.track_count, &bin_roms) {
                return Ok(());
            }
            let cue_romfile = romfiles_by_id
                .get(&cue_rom.romfile_id.unwrap())
                .unwrap()
                .as_common(connection)
                .await?;
            let cue_bin_romfile = chd_romfile
                .to_cue_bin(progress_bar, &directory, Some(cue_romfile), &bin_roms, true)
                .await?;
            if !patch_files(
                progress_bar,
                &cue_bin_romfile.bin_romfiles,
                &bin_roms,
                packing.patching,
                packing.managed_paths,
            )
            .await?
            {
                return Ok(());
            }
            let cue_romfile = &cue_bin_romfile.cue_romfile;
            let cue_directory = cue_romfile.path.parent().unwrap();
            let staged = packing.stage(connection, progress_bar, &game.name).await?;
            staged
                .pack(progress_bar, cue_romfile, cue_directory)
                .await?;
            for bin_romfile in &cue_bin_romfile.bin_romfiles {
                staged.pack(progress_bar, bin_romfile, directory).await?;
            }
            return staged.finish(progress_bar).await;
        }
        ChdType::Dvd => chd_romfile.to_iso(progress_bar, &directory).await?.romfile,
        ChdType::Hd => chd_romfile.to_rdsk(progress_bar, &directory).await?.romfile,
        ChdType::Ld => chd_romfile.to_riff(progress_bar, &directory).await?.romfile,
    };
    packing
        .patch_and_pack(
            connection,
            progress_bar,
            &disc,
            bin_roms[0],
            directory,
            &game.name,
        )
        .await
}

/// Export the games of `archives`, their ROMs by game, each as an archive of
/// its own. An archive of the type asked for is copied whole, unless its ROMs
/// are to be stripped or patched.
async fn archives_to_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    archives: IndexMap<i64, Vec<Rom>>,
    games_by_id: &HashMap<i64, Game>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    header_spec: Option<(&Header, &[Rule])>,
    packing: &Packing<'_>,
) -> Result<()> {
    let staged = header_spec.is_some() || packing.patching.is_some();
    let mut copied_romfile_ids: HashSet<i64> = HashSet::new();
    let mut entries_by_romfile_id: HashMap<i64, Vec<(String, u64, String)>> = HashMap::new();
    let mut hash_needs_by_romfile_id: HashMap<i64, (bool, bool)> = HashMap::new();
    for roms in archives.values() {
        for rom in roms {
            let entry = hash_needs_by_romfile_id
                .entry(rom.romfile_id.unwrap())
                .or_insert((false, false));
            entry.0 |= rom.md5.is_some();
            entry.1 |= rom.sha1.is_some();
        }
    }
    let mut hash_caches_by_romfile_id: HashMap<i64, ArchiveHashCache> = HashMap::new();
    'games: for (game_id, roms) in archives {
        if roms.is_empty() {
            continue;
        }
        let mut same_type_archives = vec![];
        let mut packed_roms = vec![];
        // before the first ROM is written, or the game would be exported in part
        for rom in &roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let path = romfile.as_common(connection).await?.path;
            if !staged && archive_type_of(&path)? == *packing.archive_type {
                same_type_archives.push((romfile.id, path));
                continue;
            }
            let entries = match entries_by_romfile_id.entry(romfile.id) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(parse_archive_entries(&path).await?)
                }
            };
            if or_skip_game(progress_bar, rom_entry(entries, rom, &path)).is_none() {
                continue 'games;
            }
            packed_roms.push(rom);
        }
        // copied whole, and first: the other ROMs join the one named after the game
        for (romfile_id, path) in same_type_archives {
            if copied_romfile_ids.insert(romfile_id) {
                let destination = packing
                    .destination_directory
                    .join(path.file_name().unwrap());
                copy_file(progress_bar, &path, &destination, false).await?;
                packing.written_archives.borrow_mut().insert(destination);
            }
        }
        if packed_roms.is_empty() {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let game = games_by_id
            .get(&game_id)
            .with_context(|| format!("Missing game with id {}", game_id))?;
        let archive = match staged {
            true => StagedArchive::new(connection, &game.name, header_spec, packing).await?,
            false => packing.stage(connection, progress_bar, &game.name).await?,
        };
        let mut patched = true;
        for rom in packed_roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let common_romfile = romfile.as_common(connection).await?;
            let source_archive_type = archive_type_of(&common_romfile.path)?;
            let entries = &entries_by_romfile_id[&romfile.id];
            let (need_md5, need_sha1) = hash_needs_by_romfile_id
                .get(&romfile.id)
                .copied()
                .unwrap_or((false, false));
            let hash_cache = hash_caches_by_romfile_id
                .entry(romfile.id)
                .or_insert_with(|| ArchiveHashCache::new(false, need_md5, need_sha1));
            let (entry_path, size, crc) = resolve_rom_entry_cached(
                connection,
                progress_bar,
                &common_romfile.path,
                entries,
                rom,
                Some(game.name.as_str()),
                Some(hash_cache),
            )
            .await?;
            let archive_romfile = ArchiveRomfile {
                romfile: common_romfile,
                path: entry_path,
                archive_type: source_archive_type,
                size,
                crc,
            };
            let extracted = archive_romfile
                .to_common(progress_bar, &tmp_directory)
                .await?;
            if staged {
                patched = archive
                    .add(progress_bar, &extracted.path, Path::new(&rom.name), rom)
                    .await?;
                extracted.delete(progress_bar, true).await?;
                if !patched {
                    break;
                }
            } else {
                let target_path = tmp_directory.path().join(&rom.name);
                let extracted = if extracted.path != target_path {
                    extracted.rename(progress_bar, &target_path, true).await?
                } else {
                    extracted
                };
                archive
                    .pack(progress_bar, &extracted, tmp_directory.path())
                    .await?;
                extracted.delete(progress_bar, true).await?;
            }
        }
        if patched {
            archive.finish(progress_bar).await?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn to_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    system: &System,
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    archive_type: archive::ArchiveType,
    compression: &ArchiveCompression,
    solid: bool,
    header_spec: Option<(&Header, &[Rule])>,
    patching: Option<&Patching<'_>>,
    written_archives: &RefCell<HashSet<PathBuf>>,
    managed_paths: &OnceCell<HashSet<PathBuf>>,
) -> Result<()> {
    // with either, ROMs are stripped or patched, and no archive is copied whole
    let staged = header_spec.is_some() || patching.is_some();
    let managed_paths = managed_paths
        .get_or_try_init(|| collect_managed_romfile_paths(connection))
        .await?;

    let (chds, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[CHD_EXTENSION]);
    let (gdis, chds) = partition_gdi_sets(chds, &romfiles_by_id);

    let (csos, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[CSO_EXTENSION]);

    let (nszs, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[NSZ_EXTENSION]);

    let (rvzs, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[RVZ_EXTENSION]);

    let (wuxs, roms_by_game_id) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[WUX_EXTENSION, WUA_EXTENSION],
    );

    let (zsos, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ZSO_EXTENSION]);

    let (ores, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ORE_EXTENSION]);
    let ores = by_ore(ores, &romfiles_by_id);

    let (archives, roms_by_game_id) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[SEVENZIP_EXTENSION, ZIP_EXTENSION],
    );

    let packing = Packing {
        destination_directory,
        archive_type: &archive_type,
        compression,
        solid,
        patching,
        managed_paths,
        written_archives,
    };

    export_gdi_sets(
        connection,
        progress_bar,
        destination_directory,
        gdis,
        &romfiles_by_id,
        GdiOutput::Archive {
            header_spec,
            packing: &packing,
        },
        Some(managed_paths),
    )
    .await?;

    for roms in chds.values() {
        chd_to_archive(
            connection,
            progress_bar,
            system.arcade,
            &games_by_id,
            &romfiles_by_id,
            roms,
            &packing,
        )
        .await?;
    }

    // export the other discs
    for (extension, games) in [
        (CSO_EXTENSION, csos),
        (NSZ_EXTENSION, nszs),
        (WUX_EXTENSION, wuxs),
        (RVZ_EXTENSION, rvzs),
        (ZSO_EXTENSION, zsos),
    ] {
        for roms in games.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let rom = roms.first().unwrap();
            let game = games_by_id.get(&rom.game_id).unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let source = romfile.as_common(connection).await?;
            let directory = tmp_directory.path();
            let disc = decompress_disc(progress_bar, source, extension, rom, directory).await?;
            packing
                .patch_and_pack(connection, progress_bar, &disc, rom, directory, &game.name)
                .await?;
        }
    }

    // export OREs, as the files they hold, a game's in one archive
    let mut ores_by_game: IndexMap<i64, Vec<Vec<Rom>>> = IndexMap::new();
    for roms in ores.into_values() {
        if let Some(first) = roms.first() {
            ores_by_game.entry(first.game_id).or_default().push(roms);
        }
    }
    for (game_id, ore_roms_list) in ores_by_game {
        let game = games_by_id
            .get(&game_id)
            .with_context(|| format!("Missing game with id {}", game_id))?;
        if staged {
            ores_to_staged_archive(
                connection,
                progress_bar,
                game,
                ore_roms_list,
                &romfiles_by_id,
                header_spec,
                &packing,
            )
            .await?;
            continue;
        }
        let archive = packing.stage(connection, progress_bar, &game.name).await?;
        for roms in &ore_roms_list {
            let tmp_directory = create_tmp_directory(connection).await?;
            let rom = roms.first().unwrap();
            let ore = romfiles_by_id
                .get(&rom.romfile_id.unwrap())
                .unwrap()
                .as_common(connection)
                .await?
                .as_ore()?;
            for file in ore_to_files(progress_bar, &ore, roms, tmp_directory.path()).await? {
                archive
                    .pack(progress_bar, &file, tmp_directory.path())
                    .await?;
            }
        }
        archive.finish(progress_bar).await?;
    }

    archives_to_archive(
        connection,
        progress_bar,
        archives,
        &games_by_id,
        &romfiles_by_id,
        header_spec,
        &packing,
    )
    .await?;

    // export others
    for (game_id, mut roms) in roms_by_game_id {
        if roms.is_empty() {
            continue;
        }
        let game = games_by_id
            .get(&game_id)
            .with_context(|| format!("Missing game with id {}", game_id))?;
        if staged {
            files_to_staged_archive(
                connection,
                progress_bar,
                game,
                &roms,
                &romfiles_by_id,
                header_spec,
                &packing,
            )
            .await?;
            continue;
        }
        if roms.len() > 1 || system.arcade {
            roms.retain(|rom| {
                let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
                !romfile.path.ends_with(archive_extension(&archive_type))
            });
        }
        let archive = packing.stage(connection, progress_bar, &game.name).await?;
        for rom in &roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let file = romfile.as_common(connection).await?;
            let directory = file.path.parent().unwrap();
            archive.pack(progress_bar, &file, directory).await?;
        }
        archive.finish(progress_bar).await?;
    }
    Ok(())
}

/// Whether `roms` are a GDI set, warning that it is skipped. Only complete
/// games are exported, so its sheet is among them.
async fn skip_gdi_set(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[Rom],
    format: &str,
) -> bool {
    let is_gdi_set = roms
        .iter()
        .any(|rom| has_extension(Path::new(&rom.name), GDI_EXTENSION));
    if is_gdi_set {
        let game = find_game_by_id(connection, roms.first().unwrap().game_id).await;
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" is a GDI set, not exported to {}, skipping",
                game.name, format
            ),
        );
    }
    is_gdi_set
}

/// Splits off the GDI sets that are loose, in an archive or in a CHD: one with a file in
/// an ORE and none in a CHD stays with the other games.
#[allow(clippy::type_complexity)]
fn partition_gdi_sets(
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
) -> (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) {
    roms_by_game_id.into_iter().partition(|(_, roms)| {
        is_gdi_set(roms)
            && (has_romfile(roms, romfiles_by_id, &[CHD_EXTENSION])
                || !has_romfile(roms, romfiles_by_id, &[ORE_EXTENSION]))
    })
}

/// Whether one of the files of `roms` has one of these `extensions`.
fn has_romfile<'a>(
    roms: impl IntoIterator<Item = &'a Rom>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    extensions: &[&str],
) -> bool {
    roms.into_iter().any(|rom| {
        let path = Path::new(&romfiles_by_id[&rom.romfile_id.unwrap()].path);
        extensions.iter().any(|ext| has_extension(path, ext))
    })
}

/// What [`export_gdi_sets`] makes of a set.
enum GdiOutput<'a> {
    /// An archive of all its files, stripped and patched.
    Archive {
        header_spec: Option<(&'a Header, &'a [Rule])>,
        packing: &'a Packing<'a>,
    },
    /// A CHD of its tracks.
    Chd(&'a ChdOutput<'a>),
    /// A folder of its sheet and tracks.
    Gdi,
    /// A folder of all its files, stripped and patched.
    Original {
        header_spec: Option<(&'a Header, &'a [Rule])>,
        patching: Option<&'a Patching<'a>>,
    },
}

/// Export GDI sets, `gdis`, loose, in an archive or in a CHD. One that cannot be
/// exported is skipped with a warning, but an output directory that cannot be written or
/// a full disk stops the run, which would pass for a success otherwise. `managed_paths`
/// are the library's files, when the caller has them already.
async fn export_gdi_sets(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &Path,
    gdis: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    output: GdiOutput<'_>,
    managed_paths: Option<&HashSet<PathBuf>>,
) -> Result<()> {
    if gdis.is_empty() {
        return Ok(());
    }
    let collected_paths;
    let managed_paths = match managed_paths {
        Some(managed_paths) => managed_paths,
        None => {
            collected_paths = collect_managed_romfile_paths(connection).await?;
            &collected_paths
        }
    };
    for (game_id, roms) in &gdis {
        let game = find_game_by_id(connection, *game_id).await;
        // on the same file system as the places, for each file to get there by a rename
        let staging_directory = tempfile::Builder::new()
            .prefix(".oxyromon-")
            .tempdir_in(destination_directory)
            .with_context(|| {
                format!("Failed to write to \"{}\"", destination_directory.display())
            })?;
        let exported = export_gdi_set(
            connection,
            progress_bar,
            destination_directory,
            staging_directory.path(),
            &game,
            roms,
            romfiles_by_id,
            managed_paths,
            &output,
        )
        .await
        .with_context(|| format!("Failed to export \"{}\"", game.name));
        if exported.as_ref().is_err_and(is_disk_full) {
            return exported;
        }
        or_skip_game(progress_bar, exported);
    }
    Ok(())
}

fn is_disk_full(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| match cause.downcast_ref() {
            // the 7Z crate's error does not give its cause as its source
            Some(sevenz_rust2::Error::Io(error, _)) => Some(error),
            _ => cause.downcast_ref::<std::io::Error>(),
        })
        .any(|error| error.kind() == std::io::ErrorKind::StorageFull)
}

/// Export the GDI set of `game`, named after it: names like `disc.gdi` and
/// `track01.bin` repeat across games. Its files are put in their places only once they
/// are all made, and those of an earlier export stay when one cannot be.
#[allow(clippy::too_many_arguments)]
async fn export_gdi_set(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &Path,
    staging_directory: &Path,
    game: &Game,
    roms: &[Rom],
    romfiles_by_id: &HashMap<i64, Romfile>,
    managed_paths: &HashSet<PathBuf>,
    output: &GdiOutput<'_>,
) -> Result<()> {
    let is_archived = has_romfile(roms, romfiles_by_id, &[SEVENZIP_EXTENSION, ZIP_EXTENSION]);
    // the sheet and its tracks do for the others
    let needs_all_files = matches!(
        output,
        GdiOutput::Archive { .. } | GdiOutput::Original { .. }
    );
    // where a set goes that is exported to one file, told before a disc is extracted
    let extension = match output {
        GdiOutput::Archive { packing, .. } => Some(archive_extension(packing.archive_type)),
        GdiOutput::Chd(_) => Some(CHD_EXTENSION),
        GdiOutput::Gdi | GdiOutput::Original { .. } => None,
    };
    let place = match extension {
        Some(extension) => {
            let place = destination_directory.join(format!("{}.{extension}", game.name));
            ensure_free_place(&place, managed_paths).await?;
            place
        }
        None => destination_directory.join(&game.name),
    };
    let exporting = format!("Exporting to \"{}\"", place.display());
    let header = find_header_by_system_id(connection, game.system_id).await;
    let tmp_directory = create_tmp_directory(connection).await?;
    let directory = tmp_directory.path();
    let is_in_chd = has_romfile(roms, romfiles_by_id, &[CHD_EXTENSION]);
    let mut files = if is_in_chd {
        let set = find_gdi_chd(
            connection,
            progress_bar,
            &header,
            roms,
            romfiles_by_id,
            needs_all_files,
        )
        .await?;
        // copied as another game's is, but for a delta
        if matches!(output, GdiOutput::Chd(_)) && set.chd_romfile.parent_sha1.is_none() {
            print_action(progress_bar, &exporting);
            let path = staging_directory.join("chd");
            copy_file(progress_bar, &set.chd_romfile.romfile.path, &path, true).await?;
            return replace_files(progress_bar, vec![(path, place)], staging_directory);
        }
        extract_gdi_chd(
            connection,
            progress_bar,
            &header,
            &set.chd_romfile,
            &set.track_roms,
            set.gdi_rom,
            &set.loose_files,
            directory,
        )
        .await?
    } else if is_archived {
        let files = extract_game(
            connection,
            progress_bar,
            game,
            roms,
            romfiles_by_id,
            directory,
        );
        let Some(files) = files.await? else {
            return Ok(());
        };
        files
    } else if has_romfile(roms, romfiles_by_id, NON_ORIGINAL_EXTENSIONS) {
        bail!("One of its files is not in its original format");
    } else {
        let roms: Vec<&Rom> = roms.iter().collect();
        romfiles_as_common(connection, romfiles_by_id, &roms).await?
    };

    // only a copy of every file does without the sheet
    if !needs_all_files {
        let set = assemble_gdi(connection, progress_bar, &header, files).await?;
        if let GdiOutput::Chd(chd_output) = output {
            print_action(progress_bar, &exporting);
            // whole: a delta needs the CHD of the game's first disc, which may not be
            // exported with it
            let chd = set
                .gdi
                .to_chd(
                    progress_bar,
                    &staging_directory,
                    chd_output.cd_compression_algorithms,
                    chd_output.cd_hunk_size,
                    None,
                )
                .await?;
            let staged_files = vec![(chd.romfile.path, place)];
            return replace_files(progress_bar, staged_files, staging_directory);
        }
        files = vec![(set.gdi_rom, set.gdi.gdi_romfile)];
        files.extend(set.track_roms.into_iter().zip(set.gdi.track_romfiles));
    }

    if let GdiOutput::Archive {
        header_spec,
        packing,
    } = *output
    {
        print_action(progress_bar, &exporting);
        let is_rewritten = header_spec.is_some() || packing.patching.is_some();
        let archive = match is_rewritten {
            true => StagedArchive::new(connection, &game.name, header_spec, packing).await?,
            false => packing.stage(connection, progress_bar, &game.name).await?,
        };
        for (rom, file) in &files {
            if is_rewritten {
                let name = Path::new(&rom.name);
                if !archive.add(progress_bar, &file.path, name, rom).await? {
                    return Ok(());
                }
            } else {
                archive.pack(progress_bar, file, directory).await?;
            }
        }
        return archive.finish(progress_bar).await;
    }

    for (rom, _) in &files {
        ensure_free_place(&place.join(&rom.name), managed_paths).await?;
    }
    print_action(progress_bar, &exporting);
    let mut staged_files = Vec::with_capacity(files.len());
    for (index, (rom, file)) in files.into_iter().enumerate() {
        let path = staging_directory.join(index.to_string());
        match *output {
            GdiOutput::Original {
                header_spec,
                patching,
            } if header_spec.is_some() || patching.is_some() => {
                // a failed patch leaves the track out, as it does another game's loose file,
                // but the whole set when it is in a CHD, as it does another game's CHD
                if !write_rom(progress_bar, &file.path, &path, rom, header_spec, patching).await? {
                    if is_in_chd {
                        return Ok(());
                    }
                    continue;
                }
            }
            _ if is_archived || is_in_chd => {
                rename_file(progress_bar, &file.path, &path, true).await?
            }
            _ => copy_file(progress_bar, &file.path, &path, true).await?,
        }
        staged_files.push((path, place.join(&rom.name)));
    }
    replace_files(progress_bar, staged_files, staging_directory)
}

/// A GDI set whose tracks are in a CHD.
struct GdiChd<'a> {
    chd_romfile: ChdRomfile,
    track_roms: Vec<&'a Rom>,
    gdi_rom: &'a Rom,
    /// Its sheet, and its other files when they are needed.
    loose_files: Vec<(&'a Rom, CommonRomfile)>,
}

/// Finds the files of the GDI set `roms`, whose tracks are in a CHD. Fails unless that
/// CHD has them all, as far as its header and the sheet tell. The sheet must be good
/// unless the export `needs_all_files`, as it is then copied like any other.
async fn find_gdi_chd<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    roms: &'a [Rom],
    romfiles_by_id: &'a HashMap<i64, Romfile>,
    needs_all_files: bool,
) -> Result<GdiChd<'a>> {
    let ChdGameRoms {
        chd_romfile: romfile,
        chd_roms: track_roms,
        ..
    } = partition_chd_game_roms(roms, romfiles_by_id)?;
    let is_in_chd = |rom: &Rom| rom.romfile_id == Some(romfile.id);
    let is_sheet = |rom: &Rom| has_extension(Path::new(&rom.name), GDI_EXTENSION);
    let loose_roms: Vec<&Rom> = roms
        .iter()
        .filter(|rom| !is_in_chd(rom) && (needs_all_files || is_sheet(rom)))
        .collect();
    if let Some(rom) = loose_roms
        .iter()
        .find(|rom| has_romfile([**rom], romfiles_by_id, NON_ORIGINAL_EXTENSIONS))
    {
        let romfile = &romfiles_by_id[&rom.romfile_id.unwrap()];
        bail!("\"{}\" is not in its original format", romfile.path);
    }
    let loose_files = romfiles_as_common(connection, romfiles_by_id, &loose_roms).await?;
    let (gdi_rom, gdi_romfile) = loose_files
        .iter()
        .find(|(rom, _)| is_sheet(rom))
        .context("No GDI sheet found")?;
    // a sheet that cannot be read tells nothing here, and the tracks are then told by
    // their hashes
    let all_roms: Vec<&Rom> = roms.iter().collect();
    if let Ok(sheet) = tokio::fs::read_to_string(&gdi_romfile.path).await
        && let Some((tracks, _)) = find_gdi_track_roms(&all_roms, &sheet)
        && let Some((_, rom)) = tracks.iter().find(|(_, rom)| !is_in_chd(rom))
    {
        bail!("\"{}\" is not in \"{}\"", rom.name, romfile.path);
    }
    let chd_romfile = romfile_as_chd(connection, romfile)
        .await
        .with_context(|| format!("Failed to read \"{}\"", romfile.path))?;
    chd_romfile.check_track_count(&track_roms)?;
    if !needs_all_files {
        let sheets = loose_files.clone();
        let (_, _, sheet) = read_gdi_sheet(connection, progress_bar, header, sheets).await?;
        if order_gdi_track_roms(&track_roms, &sheet).is_none() {
            bail!(
                "\"{}\" does not list the tracks of \"{}\"",
                gdi_romfile.path.display(),
                romfile.path
            );
        }
    }
    Ok(GdiChd {
        chd_romfile,
        track_roms,
        gdi_rom,
        loose_files,
    })
}

/// Fails unless a file can be written at `place`, over one that is not the library's
/// if any.
async fn ensure_free_place(place: &Path, managed_paths: &HashSet<PathBuf>) -> Result<()> {
    ensure_not_managed_library_path(place, managed_paths).await?;
    if place.is_dir() {
        bail!("\"{}\" is a folder", place.display());
    }
    let mut folders = place.ancestors().skip(1);
    if let Some(file) = folders.find(|folder| folder.symlink_metadata().is_ok())
        && !file.is_dir()
    {
        bail!("\"{}\" is not a folder", file.display());
    }
    Ok(())
}

/// Puts each of `staged_files`, in `staging_directory`, in its place, or none: the files
/// replaced are put back when one cannot be.
fn replace_files(
    progress_bar: &ProgressBar,
    staged_files: Vec<(PathBuf, PathBuf)>,
    staging_directory: &Path,
) -> Result<()> {
    let mut swap = Swap::default();
    for (path, place) in staged_files {
        swap.set_aside(&place, staging_directory)?;
        swap.place(TempPath::try_from_path(path)?, &place)?;
    }
    swap.keep(progress_bar);
    Ok(())
}

/// Where and how [`to_chd`] writes CHDs.
struct ChdOutput<'a> {
    destination_directory: &'a PathBuf,
    cd_compression_algorithms: &'a [String],
    cd_hunk_size: &'a Option<usize>,
    dvd_compression_algorithms: &'a [String],
    dvd_hunk_size: &'a Option<usize>,
}

impl ChdOutput<'_> {
    /// Write the CD of `game`, against the CHD of its parent if there is one.
    async fn write_cd(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        disc: CueBinRomfile,
        game: &Game,
    ) -> Result<()> {
        let parent = find_parent_chd(connection, game).await?;
        disc.to_chd(
            progress_bar,
            self.destination_directory,
            self.cd_compression_algorithms,
            self.cd_hunk_size,
            parent,
        )
        .await?;
        Ok(())
    }

    /// Same, for a DVD.
    async fn write_dvd(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        disc: IsoRomfile,
        game: &Game,
    ) -> Result<()> {
        let parent = find_parent_chd(connection, game).await?;
        disc.to_chd(
            progress_bar,
            self.destination_directory,
            self.dvd_compression_algorithms,
            self.dvd_hunk_size,
            parent,
        )
        .await?;
        Ok(())
    }
}

/// The CHD of the parent of `game`, if it has one.
async fn find_parent_chd(
    connection: &mut SqliteConnection,
    game: &Game,
) -> Result<Option<CommonRomfile>> {
    match find_parent_chd_romfile_by_game(connection, game).await {
        Some(romfile) => Ok(Some(romfile.as_common(connection).await?)),
        None => Ok(None),
    }
}

#[allow(clippy::too_many_arguments)]
async fn to_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    cd_compression_algorithms: &[String],
    cd_hunk_size: &Option<usize>,
    dvd_compression_algorithms: &[String],
    dvd_hunk_size: &Option<usize>,
) -> Result<()> {
    let output = ChdOutput {
        destination_directory,
        cd_compression_algorithms,
        cd_hunk_size,
        dvd_compression_algorithms,
        dvd_hunk_size,
    };

    // before the CUE/BINs and ISOs, whose files a set can have too
    let (gdis, others) = partition_gdi_sets(roms_by_game_id, &romfiles_by_id);
    export_gdi_sets(
        connection,
        progress_bar,
        destination_directory,
        gdis,
        &romfiles_by_id,
        GdiOutput::Chd(&output),
        None,
    )
    .await?;

    let (archives, others) = partition_games_by_extensions(
        others,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);

    drop(others);

    // export OREs: a CD's as its cue sheet and tracks, a disc image's as its
    // ISO; a cartridge's has no CHD
    for roms in ores.values() {
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let ore = romfiles_by_id
            .get(&rom.romfile_id.unwrap())
            .unwrap()
            .as_common(connection)
            .await?
            .as_ore()?;
        if ore.is_rom()? || ore.is_set()? {
            print_skip(
                progress_bar,
                &format!(
                    "\"{}\" is a ROM or a floppy's image, or a set of them",
                    ore.romfile
                ),
            );
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut files = ore_to_files(progress_bar, &ore, roms, tmp_directory.path()).await?;
        if ore.is_cd()? {
            let cue_romfile = files.remove(0);
            let disc = cue_romfile.as_cue_bin(files)?;
            output
                .write_cd(connection, progress_bar, disc, game)
                .await?;
        } else {
            let disc = files.remove(0).as_iso()?;
            output
                .write_dvd(connection, progress_bar, disc, game)
                .await?;
        }
    }

    'archives: for roms in archives.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut romfiles: Vec<&Romfile> = roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();

        if romfiles.len() > 1 {
            bail!("Multiple archives found");
        }

        let romfile = romfiles.first().unwrap();

        // skip if not ISO or CUE/BIN
        if roms.len() == 1 {
            if !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
                continue;
            }
        } else {
            let is_cue_bin = roms
                .par_iter()
                .any(|rom| rom.name.ends_with(CUE_EXTENSION) || rom.name.ends_with(BIN_EXTENSION));
            if !is_cue_bin {
                continue;
            }
        }

        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();

        let (cue_roms, bin_iso_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));

        let cue_romfile = match cue_roms.first() {
            Some(&cue_rom) => {
                let Some(decoded) =
                    archive_to_common(connection, progress_bar, cue_rom, romfile, &tmp_directory)
                        .await?
                else {
                    continue;
                };
                Some(decoded.inner)
            }
            None => None,
        };

        let mut bin_iso_romfiles: Vec<CommonRomfile> = vec![];
        for rom in bin_iso_roms {
            let Some(decoded) =
                archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory).await?
            else {
                continue 'archives;
            };
            bin_iso_romfiles.push(decoded.inner);
        }

        match cue_romfile {
            Some(cue_romfile) => {
                let disc = cue_romfile.as_cue_bin(bin_iso_romfiles)?;
                output
                    .write_cd(connection, progress_bar, disc, game)
                    .await?;
            }
            None => {
                let disc = bin_iso_romfiles.pop().unwrap().as_iso()?;
                output
                    .write_dvd(connection, progress_bar, disc, game)
                    .await?;
            }
        }
    }

    for roms in cue_bins.values() {
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let cue_romfile = romfiles_by_id
            .get(&cue_roms.first().unwrap().romfile_id.unwrap())
            .unwrap()
            .as_common(connection)
            .await?;
        let mut bin_romfiles: Vec<CommonRomfile> = vec![];
        for bin_rom in &bin_roms {
            bin_romfiles.push(
                romfiles_by_id
                    .get(&bin_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(connection)
                    .await?,
            );
        }
        let disc = cue_romfile.as_cue_bin(bin_romfiles)?;
        output
            .write_cd(connection, progress_bar, disc, game)
            .await?;
    }

    for roms in isos.values() {
        if skip_gdi_set(connection, progress_bar, roms, "CHD").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let disc = romfile.as_common(connection).await?.as_iso()?;
        output
            .write_dvd(connection, progress_bar, disc, game)
            .await?;
    }

    // export CSOs, then ZSOs
    for roms in csos.values().chain(zsos.values()) {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let xso = romfile.as_common(connection).await?.as_xso().await?;
        let disc = xso.to_iso(progress_bar, &tmp_directory.path()).await?;
        output
            .write_dvd(connection, progress_bar, disc, game)
            .await?;
    }

    for roms in chds.values() {
        let Some(ChdGameRoms {
            chd_romfile: romfile,
            ..
        }) = or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
        else {
            continue;
        };
        copy_file(
            progress_bar,
            &romfile.as_common(connection).await?.path,
            &destination_directory.join(
                romfile
                    .as_common(connection)
                    .await?
                    .path
                    .file_name()
                    .unwrap(),
            ),
            false,
        )
        .await?;
    }

    Ok(())
}

async fn to_xso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    xso_type: XsoType,
) -> Result<()> {
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition XSOs of either type
    let (xsos, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION, ZSO_EXTENSION]);

    drop(others);

    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let Some(decoded) =
            archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory).await?
        else {
            continue;
        };
        decoded
            .inner
            .as_iso()?
            .to_xso(progress_bar, destination_directory, xso_type)
            .await?;
    }

    let format = xso_type.extension().to_uppercase();
    for roms in isos.values() {
        if skip_gdi_set(connection, progress_bar, roms, &format).await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_iso()?
            .to_xso(progress_bar, destination_directory, xso_type)
            .await?;
    }

    for roms in chds.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        if let Some(decoded) = chd_to_iso(connection, progress_bar, romfile, &tmp_directory).await?
        {
            decoded
                .inner
                .to_xso(progress_bar, destination_directory, xso_type)
                .await?;
        }
    }

    // export XSOs as-is
    for roms in xsos.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let common_romfile = romfile.as_common(connection).await?;
        copy_file(
            progress_bar,
            &common_romfile.path,
            &destination_directory.join(common_romfile.path.file_name().unwrap()),
            false,
        )
        .await?;
    }

    Ok(())
}

async fn to_gdi(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    // before the CUE/BINs, whose files a set can have too
    let (gdis, others) = partition_gdi_sets(roms_by_game_id, &romfiles_by_id);
    export_gdi_sets(
        connection,
        progress_bar,
        destination_directory,
        gdis,
        &romfiles_by_id,
        GdiOutput::Gdi,
        None,
    )
    .await?;

    let (archives, others) = partition_games_by_extensions(
        others,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    // export archives containing CUE/BIN
    for roms in archives.values() {
        let mut romfiles: Vec<&Romfile> = roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();
        if romfiles.len() > 1 {
            bail!("Multiple archives found");
        }
        if roms.par_iter().any(|rom| rom.name.ends_with(CUE_EXTENSION)) {
            let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
                .iter()
                .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
            let tmp_directory = create_tmp_directory(connection).await?;
            let romfile = romfiles.first().unwrap();
            let cue_rom = cue_roms.first().unwrap();
            let Some(decoded) = archive_to_cue_bin(
                connection,
                progress_bar,
                cue_rom,
                &bin_roms,
                romfile,
                &tmp_directory,
            )
            .await?
            else {
                continue;
            };
            decoded
                .inner
                .to_gdi(progress_bar, destination_directory)
                .await?;
        }
    }

    for roms in chds.values() {
        let Some(ChdGameRoms {
            chd_romfile: romfile,
            cue_rom,
            chd_roms: bin_roms,
            ..
        }) = or_skip_game(
            progress_bar,
            partition_chd_game_roms(roms, &romfiles_by_id)
                .and_then(ChdGameRoms::without_extra_roms),
        )
        else {
            continue;
        };
        let tmp_directory = create_tmp_directory(connection).await?;
        let chd_romfile = romfile_as_chd(connection, romfile).await?;

        // Only convert CD-type CHDs (Dreamcast games)
        if chd_romfile.chd_type == ChdType::Cd {
            let cue_romfile = match cue_rom {
                Some(cue_rom) => Some(
                    romfiles_by_id
                        .get(&cue_rom.romfile_id.unwrap())
                        .unwrap()
                        .as_common(connection)
                        .await?,
                ),
                None => None,
            };
            if cue_romfile.is_none() {
                print_warning(progress_bar, "No CUE file found");
                continue;
            }
            if !has_a_track_per_rom(progress_bar, romfile, chd_romfile.track_count, &bin_roms) {
                continue;
            }
            let cue_romfile = cue_romfile
                .unwrap()
                .copy(progress_bar, &tmp_directory.path(), false)
                .await?;
            chd_romfile
                .to_cue_bin(
                    progress_bar,
                    &tmp_directory.path(),
                    Some(cue_romfile),
                    &bin_roms,
                    false,
                )
                .await?
                .to_gdi(progress_bar, destination_directory)
                .await?;
        }
    }

    for roms in cue_bins.values() {
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        assemble_cue_bin(
            connection,
            &romfiles_by_id,
            cue_roms.first().unwrap(),
            &bin_roms,
        )
        .await?
        .to_gdi(progress_bar, destination_directory)
        .await?;
    }

    // a sheet that is a game by itself, as `create-dats` lists one, has no tracks to go with
    for roms in others.values() {
        if roms.len() == 1 && has_romfile(roms, &romfiles_by_id, &[GDI_EXTENSION]) {
            romfiles_by_id[&roms[0].romfile_id.unwrap()]
                .as_common(connection)
                .await?
                .copy(progress_bar, destination_directory, false)
                .await?;
        }
    }

    Ok(())
}

async fn to_nsz(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (nsps, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSP_EXTENSION]);

    drop(others);

    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(NSP_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let Some(decoded) =
            archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory).await?
        else {
            continue;
        };
        decoded
            .inner
            .as_nsp()?
            .to_nsz(progress_bar, destination_directory)
            .await?;
    }

    for roms in nsps.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_nsp()?
            .to_nsz(progress_bar, destination_directory)
            .await?;
    }

    Ok(())
}

/// Export OREs as standalone OREs, a thin one detached from its store; other
/// formats are left to `convert-roms`.
async fn to_ore(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &std::path::Path,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (ores, others) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ORE_EXTENSION]);

    drop(others);

    for roms in ores.values() {
        let ore = romfiles_by_id
            .get(&roms.first().unwrap().romfile_id.unwrap())
            .unwrap()
            .as_common(connection)
            .await?
            .as_ore()?;
        let destination = destination_directory.join(ore.romfile.path.file_name().unwrap());
        export_ore(progress_bar, &ore, &destination).await?;
    }

    Ok(())
}

/// The dumps of `extensions` among the games, loose or in their ORE, each
/// with the name of the file it is or the ORE keeps: an ORE of any other
/// dump is none to export, told by that name before it is unpacked.
async fn vita_dumps(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    extensions: &'static [&'static str],
) -> Result<Vec<(Rom, CommonRomfile, PathBuf)>> {
    let (loose, others) =
        partition_games_by_extensions(roms_by_game_id, romfiles_by_id, extensions);
    let (ores, others) = partition_games_by_extensions(others, romfiles_by_id, &[ORE_EXTENSION]);
    drop(others);

    let mut dumps = Vec::new();
    for roms in loose.into_values().chain(ores.into_values()) {
        let rom = roms.into_iter().next().unwrap();
        let common = romfiles_by_id
            .get(&rom.romfile_id.unwrap())
            .unwrap()
            .as_common(connection)
            .await?;
        if !has_extension(&common.path, ORE_EXTENSION) {
            let name = common.path.clone();
            dumps.push((rom, common, name));
            continue;
        }
        let path = common.path.clone();
        let kept = run_blocking(progress_bar, 0, move |_| {
            ore_rs::Reader::inspect(&path).map(|reader| reader.file_name().map(PathBuf::from))
        })
        .await?;
        if let Some(name) = kept.filter(|name| extensions.iter().any(|e| has_extension(name, e))) {
            dumps.push((rom, common, name));
        }
    }
    Ok(dumps)
}

/// `common`, one of [`vita_dumps`], as a dump on disk: itself, or the dump
/// its ORE holds unpacked into a temporary directory, which goes when
/// dropped. None if the ORE holds a dump of none of `extensions`.
async fn vita_dump(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    rom: &Rom,
    common: CommonRomfile,
    extensions: &[&str],
) -> Result<Option<(PathBuf, Option<TempDir>)>> {
    if !has_extension(&common.path, ORE_EXTENSION) {
        return Ok(Some((common.path, None)));
    }
    let tmp_directory = create_tmp_directory(connection).await?;
    let dump = common
        .as_ore()?
        .to_rom(progress_bar, &tmp_directory.path(), &rom.name)
        .await?;
    Ok(extensions
        .iter()
        .any(|e| has_extension(&dump.path, e))
        .then_some((dump.path, Some(tmp_directory))))
}

/// Export PS Vita VCI dumps, loose or in their ORE, as PSVgameSD dumps: one
/// way, a PSV header keeping only hashes of a VCI header's keys.
async fn to_psv(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &Path,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    const EXTENSIONS: &[&str] = &[VCI_EXTENSION];
    let dumps = vita_dumps(
        connection,
        progress_bar,
        roms_by_game_id,
        &romfiles_by_id,
        EXTENSIONS,
    )
    .await?;
    for (rom, common, _) in dumps {
        // one card unpacked at a time
        let Some((vci, _tmp)) =
            vita_dump(connection, progress_bar, &rom, common, EXTENSIONS).await?
        else {
            continue;
        };
        let destination =
            destination_directory.join(Path::new(&rom.name).with_extension(PSV_EXTENSION));
        print_action(
            progress_bar,
            &format!("Exporting \"{}\"", destination.display()),
        );
        let size = vci.metadata()?.len();
        let output = destination.clone();
        run_blocking(progress_bar, size, move |progress| {
            psv_rs::vci_to_psv(&vci, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to export \"{}\"", destination.display()))?;
        stop_action(progress_bar);
    }

    Ok(())
}

/// Export PS Vita PSV and VCI dumps, loose or in their ORE, as NoNpDrm
/// folders named after their title ID: the game's folder as the card holds
/// it, with a license made from the card's and the imported bind key. A
/// BlackFin dump or an image alone holds no card keys, and is skipped.
async fn to_nonpdrm(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &Path,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    const EXTENSIONS: &[&str] = &[IMG_EXTENSION, PSV_EXTENSION, VCI_EXTENSION];
    let dumps = vita_dumps(
        connection,
        progress_bar,
        roms_by_game_id,
        &romfiles_by_id,
        EXTENSIONS,
    )
    .await?;
    let no_keys = |rom: &Rom| {
        print_warning(
            progress_bar,
            &format!("\"{}\" holds no card keys or no game", rom.name),
        )
    };
    // read once a card needs it
    let mut bind_key = None;
    for (rom, common, name) in dumps {
        if has_extension(&name, IMG_EXTENSION) {
            no_keys(&rom);
            continue;
        }
        // one card unpacked at a time
        let Some((dump, _tmp)) =
            vita_dump(connection, progress_bar, &rom, common, EXTENSIONS).await?
        else {
            continue;
        };
        // a BlackFin dump, a .psv too, holds no card keys
        let path = dump.clone();
        let title_id = run_blocking(
            progress_bar,
            0,
            move |_| -> psv_rs::Result<Option<String>> {
                match psv_rs::Image::open(&path)?.header {
                    Some(_) => Ok(super::psv::title(&path)?.0),
                    None => Ok(None),
                }
            },
        )
        .await?;
        // a title ID names the folder: nothing else may
        let Some(title_id) =
            title_id.filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()))
        else {
            no_keys(&rom);
            continue;
        };
        let bind_key = match bind_key {
            Some(key) => key,
            None => *bind_key.insert(super::psv::bind_key(&get_data_directory()?)?),
        };
        let destination = destination_directory.join(&title_id);
        print_action(
            progress_bar,
            &format!("Exporting \"{}\"", destination.display()),
        );
        let size = dump.metadata()?.len();
        let output = destination.clone();
        run_blocking(progress_bar, size, move |progress| {
            psv_rs::to_nonpdrm(&dump, &output, &bind_key, progress)
        })
        .await
        .with_context(|| format!("Failed to export \"{}\"", destination.display()))?;
        stop_action(progress_bar);
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn to_rvz(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    compression_algorithm: &RvzCompressionAlgorithm,
    compression_level: usize,
    block_size: usize,
) -> Result<()> {
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    drop(others);

    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let Some(decoded) =
            archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory).await?
        else {
            continue;
        };
        decoded
            .inner
            .as_iso()?
            .to_rvz(
                progress_bar,
                destination_directory,
                compression_algorithm,
                compression_level,
                block_size,
            )
            .await?;
    }

    for roms in isos.values() {
        if skip_gdi_set(connection, progress_bar, roms, "RVZ").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_iso()?
            .to_rvz(
                progress_bar,
                destination_directory,
                compression_algorithm,
                compression_level,
                block_size,
            )
            .await?;
    }

    for roms in rvzs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        copy_file(
            progress_bar,
            &romfile.as_common(connection).await?.path,
            &destination_directory.join(
                romfile
                    .as_common(connection)
                    .await?
                    .path
                    .file_name()
                    .unwrap(),
            ),
            false,
        )
        .await?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn to_wbfs(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    drop(others);

    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let Some(decoded) =
            archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory).await?
        else {
            continue;
        };
        decoded
            .inner
            .as_iso()?
            .to_wbfs(progress_bar, destination_directory)
            .await?;
    }

    for roms in isos.values() {
        if skip_gdi_set(connection, progress_bar, roms, "WBFS").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_iso()?
            .to_wbfs(progress_bar, destination_directory)
            .await?;
    }

    for roms in rvzs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_rvz()?
            .to_wbfs(progress_bar, destination_directory)
            .await?;
    }

    Ok(())
}

/// A Wii U disc in the library, in whichever form it is kept: a WUD, as
/// `.wud` or Redump's `.iso`, alone or alone in an archive, a WUX, an ORE,
/// or a legacy lossless WUA. Returns the discs (with any temp directory held
/// for extraction) and the remaining non-disc games.
async fn wiiu_discs(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
) -> Result<(
    Vec<(CommonRomfile, Option<TempDir>)>,
    IndexMap<i64, Vec<Rom>>,
)> {
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );
    let mut discs = Vec::new();
    let mut remaining = IndexMap::new();
    for (game_id, roms) in archives {
        let holds_one_wud = roms.len() == 1 && {
            let name = roms[0].name.to_lowercase();
            name.ends_with(".wud") || name.ends_with(".iso")
        };
        if !holds_one_wud {
            remaining.insert(game_id, roms);
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let Some(Decoded { inner: wud, .. }) =
            archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory).await?
        else {
            continue;
        };
        if wud.clone().as_wud().is_ok() {
            discs.push((wud, Some(tmp_directory)));
        }
    }
    let (ores, others) = partition_games_by_extensions(others, romfiles_by_id, &[ORE_EXTENSION]);
    for (game_id, roms) in ores {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let ore = romfile.as_common(connection).await?.as_ore()?;
        let is_wiiu_disc = ore_rs::Reader::inspect(&ore.romfile.path)
            .is_ok_and(|reader| !reader.is_title() && reader.platform() == "wiiu");
        if !is_wiiu_disc {
            remaining.insert(game_id, roms);
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let iso = ore.to_iso(progress_bar, &tmp_directory.path()).await?;
        if iso.romfile.clone().as_wud().is_ok() {
            discs.push((iso.romfile, Some(tmp_directory)));
        } else {
            remaining.insert(game_id, roms);
        }
    }
    let (discs_in_library, others) = partition_games_by_extensions(
        others,
        romfiles_by_id,
        &[WUD_EXTENSION, ISO_EXTENSION, WUX_EXTENSION, WUA_EXTENSION],
    );
    remaining.extend(others);
    for (game_id, roms) in discs_in_library {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let disc = romfile.as_common(connection).await?;
        let is_disc = has_extension(&disc.path, WUX_EXTENSION)
            || has_extension(&disc.path, WUA_EXTENSION)
            || disc.clone().as_wud().is_ok();
        if is_disc {
            discs.push((disc, None));
        } else {
            remaining.insert(game_id, roms);
        }
    }
    Ok((discs, remaining))
}

/// A disc as a NUS folder. Updates and DLC are NUS folders already: export
/// them as ORIGINAL.
async fn to_nus(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (discs, _) = wiiu_discs(connection, progress_bar, roms_by_game_id, &romfiles_by_id).await?;
    for (disc, _tmp) in discs {
        if has_extension(&disc.path, WUA_EXTENSION) {
            disc.as_wua()?
                .to_nus(progress_bar, destination_directory)
                .await?;
        } else if has_extension(&disc.path, WUX_EXTENSION) {
            disc.as_wux()?
                .to_nus(progress_bar, destination_directory)
                .await?;
        } else {
            disc.as_wud()?
                .to_nus(progress_bar, destination_directory)
                .await?;
        }
    }
    Ok(())
}

/// A Wii U disc or NUS title as a standalone plain WUA, with the newest
/// update and DLC in the library bundled when exporting a game, as Cemu
/// bundles them.
async fn to_wua(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (discs, remaining) =
        wiiu_discs(connection, progress_bar, roms_by_game_id, &romfiles_by_id).await?;
    for (disc, _tmp) in discs {
        if has_extension(&disc.path, WUA_EXTENSION) {
            // Rebuild its disc first, to bundle what the library has since added.
            let tmp_directory = create_tmp_directory(connection).await?;
            disc.as_wua()?
                .to_wux(progress_bar, &tmp_directory.path())
                .await?
                .to_wua(connection, progress_bar, destination_directory, true)
                .await?;
        } else if has_extension(&disc.path, WUX_EXTENSION) {
            disc.as_wux()?
                .to_wua(connection, progress_bar, destination_directory, true)
                .await?;
        } else {
            disc.as_wud()?
                .to_wua(connection, progress_bar, destination_directory, true)
                .await?;
        }
    }
    for (game_id, roms) in remaining {
        let Some(tmd_rom) = roms.iter().find(|rom| is_tmd_name(&rom.name)) else {
            continue;
        };
        let game = find_game_by_id(connection, game_id).await;
        let output = destination_directory.join(format!("{}.{WUA_EXTENSION}", game.name));
        let romfile = romfiles_by_id.get(&tmd_rom.romfile_id.unwrap()).unwrap();
        let common = romfile.as_common(connection).await?;
        let Some((folder, _tmp)) = title_folder(connection, progress_bar, common).await? else {
            continue;
        };
        to_plain_wua(
            connection,
            progress_bar,
            &folder,
            &output,
            true,
            Some(&game.name),
        )
        .await?;
    }
    Ok(())
}

/// The folder holding a NUS or CDN title's files: their own, or a temporary
/// one, kept alive with it, they are extracted to from an ORE or an archive.
/// None for an ORE that holds no title.
async fn title_folder(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    common: CommonRomfile,
) -> Result<Option<(PathBuf, Option<TempDir>)>> {
    let ore = match has_extension(&common.path, ORE_EXTENSION) {
        true => Some(common.clone().as_ore()?),
        false
            if has_extension(&common.path, SEVENZIP_EXTENSION)
                || has_extension(&common.path, ZIP_EXTENSION) =>
        {
            None
        }
        false => {
            return Ok(common
                .path
                .parent()
                .map(|folder| (folder.to_path_buf(), None)));
        }
    };
    let tmp_directory = create_tmp_directory(connection).await?;
    let folder = tmp_directory.path().join("title");
    match ore {
        Some(ore) if !ore.is_title()? => return Ok(None),
        Some(ore) => ore.extract_files(progress_bar, &folder).await?,
        None => {
            create_directory(progress_bar, &folder, true).await?;
            for entry in common.as_archive(progress_bar, None).await? {
                entry.to_common(progress_bar, &folder).await?;
            }
        }
    }
    Ok(Some((folder, Some(tmp_directory))))
}

/// A 3DS title as a CIA: one imported as a CIA is copied, a CDN folder is
/// packed with its ticket, or a generic one built from the title key
/// imported for it. Wii U titles are left to WUA.
async fn to_cia(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &Path,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let data_directory = get_data_directory()?;
    for (game_id, roms) in roms_by_game_id {
        let Some(tmd_rom) = roms.iter().find(|rom| is_tmd_name(&rom.name)) else {
            continue;
        };
        let game = find_game_by_id(connection, game_id).await;
        let output = destination_directory.join(format!("{}.{CIA_EXTENSION}", game.name));
        let romfile = romfiles_by_id.get(&tmd_rom.romfile_id.unwrap()).unwrap();
        let common = romfile.as_common(connection).await?;
        if has_extension(&common.path, CIA_EXTENSION) {
            copy_file(progress_bar, &common.path, &output, false).await?;
            continue;
        }
        let Some((folder, _tmp)) = title_folder(connection, progress_bar, common).await? else {
            continue;
        };
        let tmd = folder.join(&tmd_rom.name);
        let title_id = wux_rs::parse_tmd(&tokio::fs::read(&tmd).await?)?.title_id;
        if title_id >> 48 != 0x0004 {
            continue;
        }
        let mut title = cia_rs::Title::from_cdn_folder(&folder)?;
        // without its own, a generic ticket from the console's title keys
        if title.ticket.is_none() {
            title.ticket = load_3ds_generic_ticket(&data_directory, title_id)?;
        }
        if title.ticket.is_none() {
            print_warning(
                progress_bar,
                &format!(
                    "No ticket for \"{}\": import your console's encTitleKeys.bin and certs.db",
                    game.name
                ),
            );
            continue;
        }
        let size = [&title.tmd]
            .into_iter()
            .chain(match &title.ticket {
                Some(cia_rs::Ticket::File(path)) => Some(path),
                _ => None,
            })
            .chain(title.contents.values())
            .map(|path| path.metadata().map(|metadata| metadata.len()))
            .sum::<std::io::Result<u64>>()?;
        print_action(progress_bar, &format!("Packing \"{}\"", output.display()));
        let destination = output.clone();
        run_blocking(progress_bar, size, move |progress| {
            cia_rs::pack(&title, &destination, progress)
        })
        .await
        .with_context(|| format!("Failed to pack {}", output.display()))?;
    }
    Ok(())
}

/// A disc as a WUX. A WUX has no settings, so one is copied as it is.
async fn to_wux(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (discs, _) = wiiu_discs(connection, progress_bar, roms_by_game_id, &romfiles_by_id).await?;
    for (disc, _tmp) in discs {
        if has_extension(&disc.path, WUA_EXTENSION) {
            disc.as_wua()?
                .to_wux(progress_bar, destination_directory)
                .await?;
        } else if has_extension(&disc.path, WUX_EXTENSION) {
            copy_file(
                progress_bar,
                &disc.path,
                &destination_directory.join(disc.path.file_name().unwrap()),
                false,
            )
            .await?;
        } else {
            disc.as_wud()?
                .to_wux(progress_bar, destination_directory)
                .await?;
        }
    }
    Ok(())
}

async fn to_iso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);

    drop(others);

    // export OREs holding a disc image; a CD's or a cartridge's is no ISO
    for roms in ores.values() {
        let ore = romfiles_by_id
            .get(&roms.first().unwrap().romfile_id.unwrap())
            .unwrap()
            .as_common(connection)
            .await?
            .as_ore()?;
        if ore.is_cd()? || ore.is_rom()? || ore.is_set()? {
            print_skip(progress_bar, &format!("\"{}\" holds no ISO", ore.romfile));
            continue;
        }
        ore_to_files(progress_bar, &ore, roms, destination_directory).await?;
    }

    for roms in archives.values() {
        let mut romfiles: Vec<&Romfile> = roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();
        if romfiles.len() > 1 {
            bail!("Multiple archives found");
        }
        if roms.len() == 1 && roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            let rom = roms.first().unwrap();
            let romfile = romfiles.first().unwrap();
            let Some(archive_romfile) =
                find_archived_rom(connection, progress_bar, rom, romfile).await?
            else {
                continue;
            };
            let context = || {
                format!(
                    "Failed to export \"{}\" to \"{}\"",
                    rom.name,
                    destination_directory.display()
                )
            };
            // beside the destination: the temporary directory can be too small
            // for an ISO, and one in the way is replaced only by a whole one
            let tmp_directory = create_tmp_directory_in(destination_directory)
                .await
                .with_context(context)?;
            archive_romfile
                .to_common(progress_bar, &tmp_directory)
                .await
                .with_context(context)?
                .rename(
                    progress_bar,
                    &destination_directory.join(&archive_romfile.path),
                    true,
                )
                .await?;
        } else if roms.len() >= 2 && roms.par_iter().any(|rom| rom.name.ends_with(CUE_EXTENSION)) {
            let (mut cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
                .iter()
                .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
            let tmp_directory = create_tmp_directory(connection).await?;
            let romfile = romfiles.first().unwrap();
            let cue_rom = cue_roms.pop().unwrap();
            let Some(decoded) = archive_to_cue_bin(
                connection,
                progress_bar,
                cue_rom,
                &bin_roms,
                romfile,
                &tmp_directory,
            )
            .await?
            else {
                continue;
            };
            decoded
                .inner
                .to_iso(progress_bar, destination_directory)
                .await?;
        }
    }

    for roms in cue_bins.values() {
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        assemble_cue_bin(
            connection,
            &romfiles_by_id,
            cue_roms.first().unwrap(),
            &bin_roms,
        )
        .await?
        .to_iso(progress_bar, destination_directory)
        .await?;
    }

    for roms in chds.values() {
        let Some(ChdGameRoms {
            chd_romfile: romfile,
            cue_rom,
            chd_roms: bin_roms,
            ..
        }) = or_skip_game(
            progress_bar,
            partition_chd_game_roms(roms, &romfiles_by_id)
                .and_then(ChdGameRoms::without_extra_roms),
        )
        else {
            continue;
        };
        // an ISO holds a single track
        if bin_roms.len() > 1 {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let chd_romfile = romfile_as_chd(connection, romfile).await?;
        match chd_romfile.chd_type {
            ChdType::Cd => {
                let Some(cue_rom) = cue_rom else {
                    print_warning(progress_bar, "No CUE file found");
                    continue;
                };
                let cue_romfile = romfiles_by_id
                    .get(&cue_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(connection)
                    .await?;
                chd_romfile
                    .to_cue_bin(
                        progress_bar,
                        &tmp_directory.path(),
                        Some(cue_romfile),
                        &bin_roms,
                        false,
                    )
                    .await?
                    .to_iso(progress_bar, destination_directory)
                    .await?;
            }
            ChdType::Dvd => {
                chd_romfile
                    .to_iso(progress_bar, destination_directory)
                    .await?;
            }
            ChdType::Hd | ChdType::Ld => continue,
        }
    }

    for roms in csos.values() {
        if skip_gdi_set(connection, progress_bar, roms, "ISO").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, destination_directory)
            .await?;
    }

    for roms in zsos.values() {
        if skip_gdi_set(connection, progress_bar, roms, "ISO").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, destination_directory)
            .await?;
    }

    for roms in isos.values() {
        if skip_gdi_set(connection, progress_bar, roms, "ISO").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        copy_file(
            progress_bar,
            &romfile.as_common(connection).await?.path,
            &destination_directory.join(
                romfile
                    .as_common(connection)
                    .await?
                    .path
                    .file_name()
                    .unwrap(),
            ),
            false,
        )
        .await?;
    }

    Ok(())
}

/// Records that `destination` is exported from `source`: a different `source`
/// already exported there would have this second write silently overwrite it,
/// so the export bails instead, as sort-roms does onto one path.
fn remember_exported(
    exported: &mut HashMap<PathBuf, String>,
    destination: PathBuf,
    source: &str,
) -> Result<()> {
    if let Some(previous) = exported.insert(destination.clone(), source.to_string())
        && previous != source
    {
        bail!(
            "\"{}\" and \"{}\" would both be exported to \"{}\"",
            previous,
            source,
            destination.display()
        );
    }
    Ok(())
}

/// Whether a CD's CHD, `romfile`, has a track for each of its ROMs, which is
/// reported when it has not: the tracks go to the ROMs in order, so some would
/// get another's name, or none.
fn has_a_track_per_rom(
    progress_bar: &ProgressBar,
    romfile: &Romfile,
    track_count: usize,
    bin_roms: &[&Rom],
) -> bool {
    let matches = track_count == bin_roms.len();
    if !matches {
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" holds {track_count} tracks for {} ROMs, skipping",
                romfile.path,
                bin_roms.len()
            ),
        );
    }
    matches
}

/// How [`to_original`] writes a file: where to, stripped and patched with
/// what, and what it wrote already.
struct OriginalExport<'a> {
    destination_directory: &'a PathBuf,
    header_spec: Option<(&'a Header, &'a [Rule])>,
    patching: Option<&'a Patching<'a>>,
    managed_paths: &'a HashSet<PathBuf>,
    /// Destinations written by this run, each with its source: games share one
    /// flat directory unless they are arcade or NUS, so their ROMs of alike
    /// name would overwrite each other.
    exported: HashMap<PathBuf, String>,
}

impl OriginalExport<'_> {
    /// Whether ROMs are written one by one, rather than extracted or copied
    /// whole.
    fn is_staged(&self) -> bool {
        self.header_spec.is_some() || self.patching.is_some()
    }

    /// Note that `romfile` is written to `destination`, which fails when
    /// another was.
    fn remember(&mut self, destination: PathBuf, romfile: &Romfile) -> Result<()> {
        remember_exported(&mut self.exported, destination, &romfile.path)
    }

    /// Write `rom` from `source` to `destination`, stripped and patched. When a
    /// patch fails, which is reported, the destination is free again.
    async fn write_rom(
        &mut self,
        progress_bar: &ProgressBar,
        source: &Path,
        destination: &Path,
        rom: &Rom,
    ) -> Result<()> {
        if !export_stripped_original(
            progress_bar,
            source,
            destination,
            self.header_spec,
            self.patching,
            rom,
            self.managed_paths,
        )
        .await?
        {
            self.exported.remove(destination);
        }
        Ok(())
    }
}

/// Export the game of `roms`, held in an archive, as the files it was made
/// from.
async fn archive_to_original(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    arcade: bool,
    games_by_id: &HashMap<i64, Game>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    roms: &[Rom],
    export: &mut OriginalExport<'_>,
) -> Result<()> {
    let mut romfiles: Vec<&Romfile> = roms
        .iter()
        .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
        .filter(|romfile| {
            romfile.path.ends_with(SEVENZIP_EXTENSION) || romfile.path.ends_with(ZIP_EXTENSION)
        })
        .collect();
    romfiles.dedup();
    if romfiles.len() > 1 {
        bail!("Multiple archives found");
    }
    let romfile = romfiles.first().unwrap();
    // a NUS title's files, named alike in every title, in a folder of its own
    let nus_title = roms.iter().any(|rom| is_tmd_name(&rom.name));
    let roms: Vec<&Rom> = roms
        .iter()
        .filter(|rom| rom.romfile_id.unwrap() == romfile.id)
        .collect();
    // extracted there first: a merged arcade set can file a ROM under `<clone>/`
    let tmp_directory = create_tmp_directory(connection).await?;
    let common_romfile = romfile.as_common(connection).await?;
    let archive_type = archive_type_of(&common_romfile.path)?;
    let entries = parse_archive_entries(&common_romfile.path).await?;
    // before the first ROM is written, or the game would be exported in part
    let found: Result<Vec<_>> = roms
        .iter()
        .map(|rom| rom_entry(&entries, rom, &common_romfile.path))
        .collect();
    if or_skip_game(progress_bar, found).is_none() {
        return Ok(());
    }
    let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
    let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
    let mut hash_cache = ArchiveHashCache::new(false, need_md5, need_sha1);
    for rom in &roms {
        let game = games_by_id.get(&rom.game_id).unwrap();
        let destination_directory = if arcade || nus_title {
            export.destination_directory.join(&game.name)
        } else {
            export.destination_directory.clone()
        };
        create_directory(progress_bar, &destination_directory, true).await?;
        // the ROMs are extracted flat: two games of a like ROM name
        // would have the second extraction overwrite the first
        let target_path = destination_directory.join(&rom.name);
        export.remember(target_path.clone(), romfile)?;
        let (entry_path, size, crc) = resolve_rom_entry_cached(
            connection,
            progress_bar,
            &common_romfile.path,
            &entries,
            rom,
            Some(game.name.as_str()),
            Some(&mut hash_cache),
        )
        .await?;
        let extracted = ArchiveRomfile {
            romfile: common_romfile.clone(),
            path: entry_path,
            archive_type,
            size,
            crc,
        }
        .to_common(progress_bar, &tmp_directory)
        .await?;
        if export.is_staged() {
            export
                .write_rom(progress_bar, &extracted.path, &target_path, rom)
                .await?;
            extracted.delete(progress_bar, true).await?;
        } else {
            extracted.rename(progress_bar, &target_path, true).await?;
        }
    }
    Ok(())
}

/// Export the game of `roms`, held in a CHD, as the files it was made from.
async fn chd_to_original(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfiles_by_id: &HashMap<i64, Romfile>,
    roms: &[Rom],
    export: &mut OriginalExport<'_>,
) -> Result<()> {
    let destination_directory = export.destination_directory;
    let Some(ChdGameRoms {
        chd_romfile: romfile,
        cue_rom,
        chd_roms: bin_roms,
        ..
    }) = or_skip_game(
        progress_bar,
        partition_chd_game_roms(roms, romfiles_by_id).and_then(ChdGameRoms::without_extra_roms),
    )
    else {
        return Ok(());
    };
    // the discs come out under the CHD's library name, changed to the
    // target extension: alike names across games would overwrite
    let chd_name = Path::new(&romfile.path).file_name().unwrap();
    let chd_romfile = romfile_as_chd(connection, romfile).await?;
    match chd_romfile.chd_type {
        ChdType::Cd => {
            if !has_a_track_per_rom(progress_bar, romfile, chd_romfile.track_count, &bin_roms) {
                return Ok(());
            }
            let cue_romfile = match cue_rom {
                Some(cue_rom) => Some(
                    romfiles_by_id
                        .get(&cue_rom.romfile_id.unwrap())
                        .unwrap()
                        .as_common(connection)
                        .await?,
                ),
                None => None,
            };
            // split tracks come out under the DAT names they have, a single
            // one under the CHD's, and the sheet under its library name, or
            // hidden under the CHD's when the game has none: alike names
            // across games would overwrite
            if chd_romfile.track_count > 1 {
                for rom in &bin_roms {
                    export.remember(destination_directory.join(&rom.name), romfile)?;
                }
            } else {
                export.remember(
                    destination_directory
                        .join(chd_name)
                        .with_extension(BIN_EXTENSION),
                    romfile,
                )?;
            }
            export.remember(
                match &cue_romfile {
                    Some(cue) => destination_directory.join(cue.path.file_name().unwrap()),
                    None => destination_directory
                        .join(format!(".{}", chd_name.to_string_lossy()))
                        .with_extension(CUE_EXTENSION),
                },
                romfile,
            )?;
            let cue_bin_romfile = chd_romfile
                .to_cue_bin(
                    progress_bar,
                    destination_directory,
                    cue_romfile,
                    &bin_roms,
                    false,
                )
                .await?;
            if !patch_files(
                progress_bar,
                &cue_bin_romfile.bin_romfiles,
                &bin_roms,
                export.patching,
                export.managed_paths,
            )
            .await?
            {
                // a disc missing a track is no disc: none of it is left,
                // its sheet not copied over the tracks
                for bin_romfile in &cue_bin_romfile.bin_romfiles {
                    std::fs::remove_file(&bin_romfile.path).ok();
                }
                export.exported.retain(|_, source| source != &romfile.path);
                return Ok(());
            }
            cue_bin_romfile
                .cue_romfile
                .copy(progress_bar, &destination_directory, false)
                .await?;
        }
        ChdType::Dvd | ChdType::Hd | ChdType::Ld => {
            let extension = match chd_romfile.chd_type {
                ChdType::Hd => RDSK_EXTENSION,
                ChdType::Ld => RIFF_EXTENSION,
                _ => ISO_EXTENSION,
            };
            export.remember(
                destination_directory
                    .join(chd_name)
                    .with_extension(extension),
                romfile,
            )?;
            let disc = match chd_romfile.chd_type {
                ChdType::Hd => {
                    let rdsk = chd_romfile.to_rdsk(progress_bar, destination_directory);
                    rdsk.await?.romfile
                }
                ChdType::Ld => {
                    let riff = chd_romfile.to_riff(progress_bar, destination_directory);
                    riff.await?.romfile
                }
                _ => {
                    let iso = chd_romfile.to_iso(progress_bar, destination_directory);
                    iso.await?.romfile
                }
            };
            if !patch_file(
                progress_bar,
                &disc.path,
                bin_roms[0],
                export.patching,
                export.managed_paths,
            )
            .await?
            {
                export.exported.remove(&disc.path);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn to_original(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    destination_directory: &PathBuf,
    system: &System,
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    header_spec: Option<(&Header, &[Rule])>,
    patching: Option<&Patching<'_>>,
) -> Result<()> {
    // ROMs are written one by one, rather than extracted or copied whole
    let staged = header_spec.is_some() || patching.is_some();
    let managed_paths = if staged {
        collect_managed_romfile_paths(connection).await?
    } else {
        HashSet::new()
    };

    let mut export = OriginalExport {
        destination_directory,
        header_spec,
        patching,
        managed_paths: &managed_paths,
        exported: HashMap::new(),
    };

    let (gdis, others) = partition_gdi_sets(roms_by_game_id, &romfiles_by_id);
    export_gdi_sets(
        connection,
        progress_bar,
        destination_directory,
        gdis,
        &romfiles_by_id,
        GdiOutput::Original {
            header_spec,
            patching,
        },
        staged.then_some(&managed_paths),
    )
    .await?;

    let (archives, others) = partition_games_by_extensions(
        others,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    let (nszs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSZ_EXTENSION]);

    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    let (wuxs, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[WUX_EXTENSION, WUA_EXTENSION]);

    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);
    let ores = by_ore(ores, &romfiles_by_id);

    // export OREs, as the files they hold
    for roms in ores.values() {
        let romfile = romfiles_by_id
            .get(&roms.first().unwrap().romfile_id.unwrap())
            .unwrap();
        let ore = romfile.as_common(connection).await?.as_ore()?;
        // an ORE holds its ROMs under their names, which the export writes
        // flat: an alike name across games would overwrite
        for rom in roms {
            export.remember(destination_directory.join(&rom.name), romfile)?;
        }
        if staged {
            let tmp_directory = create_tmp_directory(connection).await?;
            let extracted_files =
                ore_to_files(progress_bar, &ore, roms, tmp_directory.path()).await?;
            for rom in roms {
                let extracted_path = resolve_ore_extracted_path(
                    &extracted_files,
                    tmp_directory.path(),
                    rom,
                    roms.len(),
                )?;
                let destination = destination_directory.join(&rom.name);
                export
                    .write_rom(progress_bar, &extracted_path, &destination, rom)
                    .await?;
            }
        } else {
            ore_to_files(progress_bar, &ore, roms, destination_directory).await?;
        }
    }

    for roms in archives.values() {
        archive_to_original(
            connection,
            progress_bar,
            system.arcade,
            &games_by_id,
            &romfiles_by_id,
            roms,
            &mut export,
        )
        .await?;
    }

    for roms in chds.values() {
        chd_to_original(connection, progress_bar, &romfiles_by_id, roms, &mut export).await?;
    }

    // export the other discs
    for (extension, games) in [
        (CSO_EXTENSION, csos),
        (NSZ_EXTENSION, nszs),
        (RVZ_EXTENSION, rvzs),
        (WUX_EXTENSION, wuxs),
        (ZSO_EXTENSION, zsos),
    ] {
        for roms in games.values() {
            let rom = roms.first().unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            // the disc comes out under the library name, or the ROM's for a
            // WUD: an alike name across games would overwrite
            let library_name =
                destination_directory.join(Path::new(&romfile.path).file_name().unwrap());
            let destination = match extension {
                WUX_EXTENSION => destination_directory.join(&rom.name),
                NSZ_EXTENSION => library_name.with_extension(NSP_EXTENSION),
                _ => library_name.with_extension(ISO_EXTENSION),
            };
            export.remember(destination, romfile)?;
            let source = romfile.as_common(connection).await?;
            let disc = decompress_disc(progress_bar, source, extension, rom, destination_directory)
                .await?;
            if !patch_file(progress_bar, &disc.path, rom, patching, &managed_paths).await? {
                export.exported.remove(&disc.path);
            }
        }
    }

    // export others
    for (game_id, roms) in others {
        // a NUS title's files, named alike in every title, in a folder of its own
        let game = games_by_id.get(&game_id).unwrap();
        let nus_title = is_nus_title(connection, game).await;
        let destination_directory = match nus_title {
            true => {
                let directory = destination_directory.join(&game.name);
                create_directory(progress_bar, &directory, true).await?;
                directory
            }
            false => destination_directory.clone(),
        };
        for rom in roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let path = romfile.as_common(connection).await?.path;
            let file_name = path
                .file_name()
                .with_context(|| format!("Romfile \"{}\" has no file name", path.display()))?;
            let target_path = destination_directory.join(file_name);
            // loose files are copied flat, under their library name: two
            // games of a like name would overwrite each other
            export.remember(target_path.clone(), romfile)?;
            if staged {
                export
                    .write_rom(progress_bar, &path, &target_path, &rom)
                    .await?;
            } else {
                copy_file(progress_bar, &path, &target_path, false).await?;
            }
        }
        if nus_title {
            add_stored_ticket(connection, progress_bar, &destination_directory).await?;
            write_missing_h3(progress_bar, &destination_directory);
        }
    }

    Ok(())
}

fn verify_optional_hash(
    rom_name: &str,
    algorithm: &str,
    expected: Option<&str>,
    actual: Option<String>,
) -> Result<()> {
    if let (Some(expected), Some(actual)) = (expected, actual)
        && actual != expected.to_ascii_lowercase()
    {
        bail!(
            "{} mismatch for \"{}\": expected {}, got {}",
            algorithm,
            rom_name,
            expected,
            actual
        );
    }
    Ok(())
}

/// Copies `source` to `destination` atomically via an exclusively created
/// random sibling `.part` file, stripping a matching `header` whose `rules`
/// all match and verifying size and every present checksum on `rom` before
/// persisting into place.
#[cfg(test)]
async fn write_stripped_rom(
    progress_bar: &ProgressBar,
    source: &Path,
    destination: &Path,
    header: &Header,
    rules: &[Rule],
    rom: &Rom,
) -> Result<bool> {
    write_rom_file(
        progress_bar,
        source,
        destination,
        Some((header, rules)),
        rom,
        true,
    )
    .await
}

/// [`write_stripped_rom`], the header optional, and the checks only when
/// `verify` is given: a patched ROM no longer matches its DAT entry.
pub(crate) async fn write_rom_file(
    progress_bar: &ProgressBar,
    source: &Path,
    destination: &Path,
    header: Option<(&Header, &[Rule])>,
    rom: &Rom,
    verify: bool,
) -> Result<bool> {
    if verify && rom.crc.is_none() && rom.md5.is_none() && rom.sha1.is_none() {
        bail!("Missing checksums for \"{}\"", rom.name);
    }

    let source_path = source.to_path_buf();
    let destination_path = destination.to_path_buf();
    let raw_header_size = header.map(|(header, _)| header.size);
    let rules: Vec<Rule> = header
        .map(|(_, rules)| rules)
        .unwrap_or_default()
        .iter()
        .map(|rule| Rule {
            id: rule.id,
            start_byte: rule.start_byte,
            hex_value: rule.hex_value.clone(),
            header_id: rule.header_id,
        })
        .collect();
    let rom_name = rom.name.clone();
    let rom_size = rom.size;
    let expected_crc = rom.crc.clone().filter(|_| verify);
    let expected_md5 = rom.md5.clone().filter(|_| verify);
    let expected_sha1 = rom.sha1.clone().filter(|_| verify);
    let bar = progress_bar.clone();

    let result = tokio::task::spawn_blocking(move || -> Result<bool> {
        if paths_refer_to_same_file(&source_path, &destination_path) {
            bail!(
                "Refusing to overwrite source file \"{}\"",
                destination_path.display()
            );
        }
        let header_size = match raw_header_size {
            Some(raw_header_size) => usize::try_from(raw_header_size)
                .ok()
                .filter(|&size| size > 0)
                .with_context(|| format!("Invalid header size: {}", raw_header_size))?,
            None => 0,
        };

        let mut source_file = open_file_sync(&source_path)?;
        let source_len = source_file
            .metadata()
            .with_context(|| format!("Failed to read metadata for \"{}\"", source_path.display()))?
            .len();

        let mut prefix = Vec::with_capacity(header_size);
        (&mut source_file)
            .take(header_size as u64)
            .read_to_end(&mut prefix)
            .with_context(|| format!("Failed to read header from \"{}\"", source_path.display()))?;

        // a size of 0, no header, never matches
        let stripped = matches_header_rules(&prefix, header_size, &rules);
        if !stripped {
            source_file
                .rewind()
                .with_context(|| format!("Failed to rewind \"{}\"", source_path.display()))?;
        }

        let expected_read_len = if stripped {
            source_len.saturating_sub(header_size as u64)
        } else {
            source_len
        };
        bar.reset();
        bar.set_message(format!("Exporting \"{}\"", rom_name));
        bar.set_style(get_bytes_progress_style());
        bar.set_length(expected_read_len);

        let parent = match destination_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let mut part_file = create_part_file(parent)?;
        let part_path = part_file.path().to_path_buf();

        let mut crc_hasher = expected_crc.as_ref().map(|_| Crc32::new());
        let mut md5_hasher = expected_md5.as_ref().map(|_| Md5::new());
        let mut sha1_hasher = expected_sha1.as_ref().map(|_| Sha1::new());

        let mut buffer = vec![0u8; 64 * 1024];
        let mut written_size: u64 = 0;
        loop {
            let read = match source_file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("Failed to read \"{}\"", source_path.display()));
                }
            };
            let chunk = &buffer[..read];
            part_file
                .write_all(chunk)
                .with_context(|| format!("Failed to write \"{}\"", part_path.display()))?;
            if let Some(hasher) = crc_hasher.as_mut() {
                Digest::update(hasher, chunk);
            }
            if let Some(hasher) = md5_hasher.as_mut() {
                hasher.update(chunk);
            }
            if let Some(hasher) = sha1_hasher.as_mut() {
                hasher.update(chunk);
            }
            written_size += read as u64;
            bar.inc(read as u64);
        }
        drop(source_file);

        if verify && rom_size > 0 && written_size != rom_size as u64 {
            bail!(
                "Size mismatch for \"{}\": expected {} bytes, got {} bytes",
                rom_name,
                rom_size,
                written_size
            );
        }

        verify_optional_hash(
            &rom_name,
            "CRC",
            expected_crc.as_deref(),
            crc_hasher.map(|hasher| to_hex(&hasher.finalize())),
        )?;
        verify_optional_hash(
            &rom_name,
            "MD5",
            expected_md5.as_deref(),
            md5_hasher.map(|hasher| to_hex(&hasher.finalize())),
        )?;
        verify_optional_hash(
            &rom_name,
            "SHA1",
            expected_sha1.as_deref(),
            sha1_hasher.map(|hasher| to_hex(&hasher.finalize())),
        )?;

        part_file
            .flush()
            .with_context(|| format!("Failed to flush \"{}\"", part_path.display()))?;
        part_file
            .persist(&destination_path)
            .map_err(|err| err.error)
            .with_context(|| {
                format!(
                    "Failed to persist \"{}\" to \"{}\"",
                    part_path.display(),
                    destination_path.display()
                )
            })?;

        Ok(stripped)
    })
    .await;

    progress_bar.reset();
    progress_bar.set_message("");
    progress_bar.set_style(get_none_progress_style());

    result.context("Header-stripping export task failed")?
}

#[cfg(test)]
mod tests;
