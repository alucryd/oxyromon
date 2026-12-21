use super::alloy::is_recipe;
use super::archive;
use super::archive::{
    ArchiveCompression, ArchiveHashCache, ArchiveRomfile, AsArchive, ToArchive,
    parse_archive_entries, resolve_rom_entry_cached, type_of as archive_type_of,
};
use super::chd::{ChdType, ToChd, ToRdsk, ToRiff};
use super::common::Patch;
use super::common::*;
use super::config::*;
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
    AsWua, AsWud, AsWux, ToNus, ToWua, ToWux, add_stored_ticket, disc_to_wud, has_extension,
    is_nus_title, is_tmd_name, to_plain_wua, write_missing_h3,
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
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::mem::drop;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tempfile::TempDir;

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
                .help("Select systems by name")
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

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let systems = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => {
            let mut systems: Vec<System> = vec![];
            for system_name in system_names {
                systems.append(&mut find_systems_by_name_like(connection, system_name).await);
            }
            systems.dedup_by_key(|system| system.id);
            systems
        }
        None => prompt_for_systems(connection, None, false, false, false).await?,
    };
    let strip_header = matches.get_flag("STRIP_HEADER");
    let patch = matches.get_flag("PATCH");
    let format = match matches.get_one::<String>("FORMAT") {
        Some(format) => format.as_str().to_owned(),
        None => {
            let formats = if strip_header || patch {
                STRIP_HEADER_FORMATS
            } else {
                ALL_FORMATS
            };
            formats
                .get(select(formats, "Please select a format", None, None)?)
                .map(|&s| s.to_owned())
                .unwrap()
        }
    };

    if strip_header && !STRIP_HEADER_FORMATS.contains(&format.as_str()) {
        bail!("--strip-header is only supported for ORIGINAL, ZIP and 7Z formats");
    }
    if patch && !STRIP_HEADER_FORMATS.contains(&format.as_str()) {
        bail!("--patch is only supported for ORIGINAL, ZIP and 7Z formats");
    }

    let destination_directory =
        get_canonicalized_path(matches.get_one::<String>("DIRECTORY").unwrap()).await?;
    create_directory(progress_bar, &destination_directory, true).await?;

    if !matches!(
        format.as_str(),
        "7Z" | "CHD"
            | "CIA"
            | "CSO"
            | "GDI"
            | "ISO"
            | "NONPDRM"
            | "NSZ"
            | "NUS"
            | "ORE"
            | "ORIGINAL"
            | "PSV"
            | "RVZ"
            | "WBFS"
            | "WUA"
            | "WUX"
            | "ZIP"
            | "ZSO"
    ) {
        bail!("Not supported");
    }

    for system in systems {
        print_header(progress_bar, &format!("Processing \"{}\"", system.name));

        if format == "GDI" && !system.name.contains("Dreamcast") {
            print_warning(
                progress_bar,
                "GDI format is only supported for Dreamcast systems",
            );
            continue;
        }

        if system.arcade && !ARCADE_FORMATS.contains(&format.as_str()) {
            print_warning(
                progress_bar,
                &format!("Only {:?} are supported for arcade systems", ARCADE_FORMATS),
            );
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

        match format.as_str() {
            "ORIGINAL" => {
                to_original(
                    connection,
                    progress_bar,
                    &destination_directory,
                    &system,
                    games_by_id,
                    roms_by_game_id,
                    romfiles_by_id,
                    header_spec,
                    patching.as_ref(),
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
                let solid =
                    get_bool(connection, "SEVENZIP_SOLID_COMPRESSION", Some(system.id)).await;
                to_archive(
                    connection,
                    progress_bar,
                    &destination_directory,
                    &system,
                    games_by_id,
                    roms_by_game_id,
                    romfiles_by_id,
                    archive::ArchiveType::Sevenzip,
                    &compression,
                    solid,
                    header_spec,
                    patching.as_ref(),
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
                    &destination_directory,
                    &system,
                    games_by_id,
                    roms_by_game_id,
                    romfiles_by_id,
                    archive::ArchiveType::Zip,
                    &compression,
                    false,
                    header_spec,
                    patching.as_ref(),
                )
                .await?
            }
            "ISO" => {
                to_iso(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "CHD" => {
                let cd_compression_algorithms =
                    get_list(connection, "CHD_CD_COMPRESSION_ALGORITHMS", Some(system.id)).await;
                let cd_hunk_size =
                    get_integer(connection, "CHD_CD_HUNK_SIZE", Some(system.id)).await;
                let dvd_compression_algorithms = get_list(
                    connection,
                    "CHD_DVD_COMPRESSION_ALGORITHMS",
                    Some(system.id),
                )
                .await;
                let dvd_hunk_size =
                    get_integer(connection, "CHD_DVD_HUNK_SIZE", Some(system.id)).await;
                to_chd(
                    connection,
                    progress_bar,
                    &destination_directory,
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
                    &destination_directory,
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
                    &destination_directory,
                    games_by_id,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "NSZ" => {
                to_nsz(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "ORE" => {
                to_ore(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "NONPDRM" => {
                to_nonpdrm(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "PSV" => {
                to_psv(
                    connection,
                    progress_bar,
                    &destination_directory,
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
                    &destination_directory,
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
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "NUS" => {
                to_nus(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "CIA" => {
                to_cia(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "WUA" => {
                to_wua(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "WUX" => {
                to_wux(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                )
                .await?
            }
            "ZSO" => {
                to_xso(
                    connection,
                    progress_bar,
                    &destination_directory,
                    roms_by_game_id,
                    romfiles_by_id,
                    XsoType::Zso,
                )
                .await?
            }
            _ => bail!("Not supported"),
        }

        print_separator(progress_bar);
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
        let resolved = tokio::fs::canonicalize(&path).await.unwrap_or(path);
        managed_paths.insert(resolved);
    }
    Ok(managed_paths)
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

async fn finalize_staged_archive(
    progress_bar: &ProgressBar,
    archive_stage: TempDir,
    destination_directory: &Path,
    game_name: &str,
    archive_type: &archive::ArchiveType,
) -> Result<()> {
    let archive_name = format!("{}.{}", game_name, archive_extension(archive_type));
    rename_file(
        progress_bar,
        &archive_stage.path().join(&archive_name),
        &destination_directory.join(&archive_name),
        true,
    )
    .await?;
    archive_stage
        .close()
        .context("Failed to remove temporary export staging directory")?;
    Ok(())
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

struct StripArchiveContext<'a> {
    staged_directory: &'a Path,
    archive_stage_directory: &'a Path,
    game_name: &'a str,
    header_spec: Option<(&'a Header, &'a [Rule])>,
    patching: Option<&'a Patching<'a>>,
    archive_type: &'a archive::ArchiveType,
    compression: &'a ArchiveCompression,
    solid: bool,
}

/// False when a patch failed, which is reported.
async fn strip_and_pack_rom(
    progress_bar: &ProgressBar,
    source_path: &Path,
    staged_relative_name: &Path,
    rom: &Rom,
    ctx: &StripArchiveContext<'_>,
) -> Result<bool> {
    let staged_path = ctx.staged_directory.join(staged_relative_name);
    if !write_rom(
        progress_bar,
        source_path,
        &staged_path,
        rom,
        ctx.header_spec,
        ctx.patching,
    )
    .await?
    {
        return Ok(false);
    }
    let stripped = CommonRomfile::from_path(&staged_path)?;
    stripped
        .to_archive(
            progress_bar,
            &ctx.staged_directory,
            &ctx.archive_stage_directory,
            ctx.game_name,
            ctx.archive_type,
            ctx.compression,
            ctx.solid,
        )
        .await?;
    stripped.delete(progress_bar, true).await?;
    Ok(true)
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
) -> Result<()> {
    // ROMs are staged one by one, and the archive packed only once all are
    let staged = header_spec.is_some() || patching.is_some();
    let managed_paths = if staged {
        collect_managed_romfile_paths(connection).await?
    } else {
        HashSet::new()
    };

    // partition CHDs
    let (chds, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition CSOs
    let (csos, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition NSZs
    let (nszs, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[NSZ_EXTENSION]);

    // partition RVZs
    let (rvzs, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[RVZ_EXTENSION]);

    // partition WUXs and WUAs
    let (wuxs, roms_by_game_id) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[WUX_EXTENSION, WUA_EXTENSION],
    );

    // partition ZSOs
    let (zsos, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ZSO_EXTENSION]);

    // partition OREs
    let (ores, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ORE_EXTENSION]);
    let ores = by_ore(ores, &romfiles_by_id);

    // partition archives
    let (archives, roms_by_game_id) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[SEVENZIP_EXTENSION, ZIP_EXTENSION],
    );

    // export CHDs
    for roms in chds.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let Some(partitioned) =
            or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
        else {
            continue;
        };
        let first_chd_rom = partitioned
            .chd_roms
            .first()
            .context("CHD has no associated ROMs")?;
        let game = games_by_id
            .get(&first_chd_rom.game_id)
            .context("Missing game for CHD")?;
        let Some(chd_romfile) = or_skip_gdi_game(
            progress_bar,
            partitioned.gdi_rom.is_some(),
            romfile_as_chd(connection, partitioned.chd_romfile).await,
        )?
        else {
            continue;
        };
        // the companions of a GDI game whose CHD is its CD are packed with it, any other ROM
        // beside a CHD would be left out. A CD without its sheet is skipped below, and an
        // arcade game's disk is exported whatever the archive beside it holds
        if (chd_romfile.chd_type != ChdType::Cd
            || (partitioned.gdi_rom.is_none() && partitioned.cue_rom.is_some()))
            && partitioned.extra_roms.iter().any(|rom| {
                let archived = rom
                    .romfile_id
                    .and_then(|romfile_id| romfiles_by_id.get(&romfile_id))
                    .is_some_and(|romfile| {
                        ARCHIVE_EXTENSIONS
                            .iter()
                            .any(|extension| romfile.path.ends_with(extension))
                    });
                !(system.arcade && archived)
            })
        {
            print_warning(progress_bar, "ROMs beside the CHD, skipping");
            continue;
        }
        match chd_romfile.chd_type {
            ChdType::Cd => {
                if let Some(gdi_rom) = partitioned.gdi_rom {
                    let gdi_romfile_id = gdi_rom
                        .romfile_id
                        .with_context(|| format!("GDI ROM \"{}\" has no romfile", gdi_rom.name))?;
                    let gdi_romfile = romfiles_by_id
                        .get(&gdi_romfile_id)
                        .with_context(|| format!("Missing romfile {gdi_romfile_id}"))?
                        .as_common(connection)
                        .await?;
                    let Some(track_roms) = or_skip_game(
                        progress_bar,
                        order_gdi_track_roms(&partitioned.chd_roms, &gdi_romfile.path),
                    ) else {
                        continue;
                    };
                    let Some(extra_romfiles) = or_skip_game(
                        progress_bar,
                        companion_romfiles(connection, &romfiles_by_id, &partitioned.extra_roms)
                            .await,
                    ) else {
                        continue;
                    };
                    let Some(gdi_set) = or_skip_game(
                        progress_bar,
                        chd_romfile
                            .to_gdi(
                                progress_bar,
                                &tmp_directory.path(),
                                Some(gdi_romfile),
                                &track_roms,
                                true,
                            )
                            .await,
                    ) else {
                        continue;
                    };
                    if !patch_files(
                        progress_bar,
                        &gdi_set.track_romfiles,
                        &track_roms,
                        patching,
                        &managed_paths,
                    )
                    .await?
                    {
                        continue;
                    }
                    let gdi_parent = gdi_set
                        .gdi_romfile
                        .path
                        .parent()
                        .context("GDI file has no parent directory")?;
                    gdi_set
                        .gdi_romfile
                        .to_archive(
                            progress_bar,
                            &gdi_parent,
                            destination_directory,
                            &game.name,
                            &archive_type,
                            compression,
                            solid,
                        )
                        .await?;
                    for track_romfile in gdi_set.track_romfiles {
                        track_romfile
                            .to_archive(
                                progress_bar,
                                &tmp_directory.path(),
                                destination_directory,
                                &game.name,
                                &archive_type,
                                compression,
                                solid,
                            )
                            .await?;
                    }
                    for extra_romfile in extra_romfiles {
                        let extra_parent = extra_romfile
                            .path
                            .parent()
                            .context("Extra ROM file has no parent directory")?;
                        extra_romfile
                            .to_archive(
                                progress_bar,
                                &extra_parent,
                                destination_directory,
                                &game.name,
                                &archive_type,
                                compression,
                                solid,
                            )
                            .await?;
                    }
                } else {
                    let Some(cue_rom) = partitioned.cue_rom else {
                        print_warning(progress_bar, "No CUE or GDI file, skipping");
                        continue;
                    };
                    let cue_romfile_id = cue_rom
                        .romfile_id
                        .with_context(|| format!("CUE ROM \"{}\" has no romfile", cue_rom.name))?;
                    let cue_romfile = romfiles_by_id
                        .get(&cue_romfile_id)
                        .with_context(|| format!("Missing romfile {cue_romfile_id}"))?
                        .as_common(connection)
                        .await?;
                    let cue_bin_romfile = chd_romfile
                        .to_cue_bin(
                            progress_bar,
                            &tmp_directory.path(),
                            Some(cue_romfile),
                            &partitioned.chd_roms,
                            true,
                        )
                        .await?;
                    if !patch_files(
                        progress_bar,
                        &cue_bin_romfile.bin_romfiles,
                        &partitioned.chd_roms,
                        patching,
                        &managed_paths,
                    )
                    .await?
                    {
                        continue;
                    }
                    cue_bin_romfile
                        .cue_romfile
                        .to_archive(
                            progress_bar,
                            &cue_bin_romfile.cue_romfile.path.parent().unwrap(),
                            destination_directory,
                            &game.name,
                            &archive_type,
                            compression,
                            solid,
                        )
                        .await?;
                    for bin_romfile in cue_bin_romfile.bin_romfiles {
                        bin_romfile
                            .to_archive(
                                progress_bar,
                                &tmp_directory.path(),
                                destination_directory,
                                &game.name,
                                &archive_type,
                                compression,
                                solid,
                            )
                            .await?;
                    }
                }
            }
            ChdType::Dvd => {
                let romfile = chd_romfile
                    .to_iso(progress_bar, &tmp_directory.path())
                    .await?
                    .romfile;
                if !patch_file(
                    progress_bar,
                    &romfile.path,
                    first_chd_rom,
                    patching,
                    &managed_paths,
                )
                .await?
                {
                    continue;
                }
                romfile
                    .to_archive(
                        progress_bar,
                        &tmp_directory.path(),
                        destination_directory,
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
            }
            ChdType::Hd => {
                let romfile = chd_romfile
                    .to_rdsk(progress_bar, &tmp_directory.path())
                    .await?
                    .romfile;
                if !patch_file(
                    progress_bar,
                    &romfile.path,
                    first_chd_rom,
                    patching,
                    &managed_paths,
                )
                .await?
                {
                    continue;
                }
                romfile
                    .to_archive(
                        progress_bar,
                        &tmp_directory.path(),
                        destination_directory,
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
            }
            ChdType::Ld => {
                let romfile = chd_romfile
                    .to_riff(progress_bar, &tmp_directory.path())
                    .await?
                    .romfile;
                if !patch_file(
                    progress_bar,
                    &romfile.path,
                    first_chd_rom,
                    patching,
                    &managed_paths,
                )
                .await?
                {
                    continue;
                }
                romfile
                    .to_archive(
                        progress_bar,
                        &tmp_directory.path(),
                        destination_directory,
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
            }
        }
    }

    // export CSOs
    for roms in csos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            continue;
        }
        romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                destination_directory,
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;
    }

    // export NSZs
    for roms in nszs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_nsz()?
            .to_nsp(progress_bar, &tmp_directory.path())
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            continue;
        }
        romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                destination_directory,
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;
    }

    // export WUXs and WUAs
    for roms in wuxs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(connection).await?;
        let romfile = disc_to_wud(progress_bar, source, &tmp_directory.path().join(&rom.name))
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            continue;
        }
        romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                destination_directory,
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;
    }

    // export RVZs
    for roms in rvzs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_rvz()?
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            continue;
        }
        romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                destination_directory,
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;
    }

    // export ZSOs
    for roms in zsos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            continue;
        }
        romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                destination_directory,
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;
    }

    // export OREs, as the files they hold
    if staged {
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
            let destination_archive = destination_directory.join(format!(
                "{}.{}",
                game.name,
                archive_extension(&archive_type)
            ));
            ensure_not_managed_library_path(&destination_archive, &managed_paths).await?;
            let archive_stage = create_tmp_directory(connection).await?;
            let mut patched = true;
            'ores: for roms in ore_roms_list {
                let first_rom = roms.first().context("Missing ROM in ORE group")?;
                let romfile_id = first_rom
                    .romfile_id
                    .with_context(|| format!("Missing romfile id for \"{}\"", first_rom.name))?;
                let ore = romfiles_by_id
                    .get(&romfile_id)
                    .with_context(|| format!("Missing romfile with id {}", romfile_id))?
                    .as_common(connection)
                    .await?
                    .as_ore()?;
                let tmp_directory = create_tmp_directory(connection).await?;
                let staged_roms = create_tmp_directory(connection).await?;
                let strip_ctx = StripArchiveContext {
                    staged_directory: staged_roms.path(),
                    archive_stage_directory: archive_stage.path(),
                    game_name: &game.name,
                    header_spec,
                    patching,
                    archive_type: &archive_type,
                    compression,
                    solid,
                };
                let extracted_files =
                    ore_to_files(progress_bar, &ore, &roms, tmp_directory.path()).await?;
                for rom in &roms {
                    let extracted_path = resolve_ore_extracted_path(
                        &extracted_files,
                        tmp_directory.path(),
                        rom,
                        roms.len(),
                    )?;
                    if !strip_and_pack_rom(
                        progress_bar,
                        &extracted_path,
                        Path::new(&rom.name),
                        rom,
                        &strip_ctx,
                    )
                    .await?
                    {
                        patched = false;
                        break 'ores;
                    }
                }
            }
            if !patched {
                continue;
            }
            finalize_staged_archive(
                progress_bar,
                archive_stage,
                destination_directory,
                &game.name,
                &archive_type,
            )
            .await?;
        }
    } else {
        for roms in ores.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let rom = roms.first().unwrap();
            let game = games_by_id.get(&rom.game_id).unwrap();
            let ore = romfiles_by_id
                .get(&rom.romfile_id.unwrap())
                .unwrap()
                .as_common(connection)
                .await?
                .as_ore()?;
            for file in ore_to_files(progress_bar, &ore, roms, tmp_directory.path()).await? {
                file.to_archive(
                    progress_bar,
                    &tmp_directory.path(),
                    destination_directory,
                    &game.name,
                    &archive_type,
                    compression,
                    solid,
                )
                .await?;
            }
        }
    }

    // export archives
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
    for (game_id, roms) in archives {
        if roms.is_empty() {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let game = games_by_id
            .get(&game_id)
            .with_context(|| format!("Missing game with id {}", game_id))?;
        let staged = if staged {
            let destination_archive = destination_directory.join(format!(
                "{}.{}",
                game.name,
                archive_extension(&archive_type)
            ));
            ensure_not_managed_library_path(&destination_archive, &managed_paths).await?;
            Some((
                create_tmp_directory(connection).await?,
                create_tmp_directory(connection).await?,
            ))
        } else {
            None
        };
        let strip_ctx = staged
            .as_ref()
            .map(|(staged_roms, archive_stage)| StripArchiveContext {
                staged_directory: staged_roms.path(),
                archive_stage_directory: archive_stage.path(),
                game_name: &game.name,
                header_spec,
                patching,
                archive_type: &archive_type,
                compression,
                solid,
            });
        let mut patched = true;
        for rom in &roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let common_romfile = romfile.as_common(connection).await?;
            let source_archive_type = archive_type_of(&common_romfile.path)?;
            // skip archives that are the same type unless rewriting their ROMs
            if strip_ctx.is_none() && source_archive_type == archive_type {
                if copied_romfile_ids.insert(romfile.id) {
                    copy_file(
                        progress_bar,
                        &common_romfile.path,
                        &destination_directory.join(common_romfile.path.file_name().unwrap()),
                        false,
                    )
                    .await?;
                }
                continue;
            }
            let entries = match entries_by_romfile_id.entry(romfile.id) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(parse_archive_entries(&common_romfile.path).await?)
                }
            };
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
            if let Some(strip_ctx) = strip_ctx.as_ref() {
                patched = strip_and_pack_rom(
                    progress_bar,
                    &extracted.path,
                    Path::new(&rom.name),
                    rom,
                    strip_ctx,
                )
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
                extracted
                    .to_archive(
                        progress_bar,
                        &tmp_directory.path(),
                        destination_directory,
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
                extracted.delete(progress_bar, true).await?;
            }
        }
        if let Some((_, archive_stage)) = staged.filter(|_| patched) {
            finalize_staged_archive(
                progress_bar,
                archive_stage,
                destination_directory,
                &game.name,
                &archive_type,
            )
            .await?;
        }
    }

    // export others
    for (game_id, mut roms) in roms_by_game_id {
        if staged {
            if roms.is_empty() {
                continue;
            }
            let game = games_by_id
                .get(&game_id)
                .with_context(|| format!("Missing game with id {}", game_id))?;
            let destination_archive = destination_directory.join(format!(
                "{}.{}",
                game.name,
                archive_extension(&archive_type)
            ));
            ensure_not_managed_library_path(&destination_archive, &managed_paths).await?;
            let staged_roms = create_tmp_directory(connection).await?;
            let archive_stage = create_tmp_directory(connection).await?;
            let strip_ctx = StripArchiveContext {
                staged_directory: staged_roms.path(),
                archive_stage_directory: archive_stage.path(),
                game_name: &game.name,
                header_spec,
                patching,
                archive_type: &archive_type,
                compression,
                solid,
            };
            let mut patched = true;
            for rom in &roms {
                let romfile_id = rom
                    .romfile_id
                    .with_context(|| format!("Missing romfile id for \"{}\"", rom.name))?;
                let romfile = romfiles_by_id
                    .get(&romfile_id)
                    .with_context(|| format!("Missing romfile with id {}", romfile_id))?;
                let source_path = romfile.as_common(connection).await?.path;
                let file_name = source_path.file_name().with_context(|| {
                    format!("Romfile \"{}\" has no file name", source_path.display())
                })?;
                patched = strip_and_pack_rom(
                    progress_bar,
                    &source_path,
                    Path::new(file_name),
                    rom,
                    &strip_ctx,
                )
                .await?;
                if !patched {
                    break;
                }
            }
            if !patched {
                continue;
            }
            finalize_staged_archive(
                progress_bar,
                archive_stage,
                destination_directory,
                &game.name,
                &archive_type,
            )
            .await?;
        } else if roms.len() == 1 && !system.arcade {
            let rom = roms.first().unwrap();
            let game = games_by_id.get(&rom.game_id).unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            romfile
                .as_common(connection)
                .await?
                .to_archive(
                    progress_bar,
                    &romfile.as_common(connection).await?.path.parent().unwrap(),
                    destination_directory,
                    &game.name,
                    &archive_type,
                    compression,
                    solid,
                )
                .await?;
        } else {
            let game = games_by_id.get(&game_id).unwrap();
            roms.retain(|rom| {
                let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
                !(romfile.path.ends_with(match archive_type {
                    archive::ArchiveType::Sevenzip => SEVENZIP_EXTENSION,
                    archive::ArchiveType::Zip => ZIP_EXTENSION,
                }))
            });
            let romfiles = roms
                .iter()
                .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
                .collect::<Vec<&Romfile>>();
            for romfile in &romfiles {
                romfile
                    .as_common(connection)
                    .await?
                    .to_archive(
                        progress_bar,
                        &romfile.as_common(connection).await?.path.parent().unwrap(),
                        destination_directory,
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
            }
        }
    }
    Ok(())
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
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition CUE/BINs
    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    // partition loose GDIs before ISOs so GDI sets with .iso tracks are not stolen by ISOs;
    // a GDI game already in a CHD, its sheet kept loose, goes with the CHDs
    let (gdis, others): (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) =
        others.into_iter().partition(|(_, roms)| {
            let romfiles = || {
                roms.iter()
                    .filter_map(|rom| rom.romfile_id.and_then(|id| romfiles_by_id.get(&id)))
            };
            romfiles().any(|rf| is_gdi_name(&rf.path))
                && !romfiles().any(|rf| rf.path.ends_with(CHD_EXTENSION))
        });

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition CSOs
    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition ZSOs
    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    // partition CHDs
    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition OREs
    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);

    // drop others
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
        let parent_chd_romfile = match find_parent_chd_romfile_by_game(connection, game).await {
            Some(romfile) => Some(romfile.as_common(connection).await?),
            None => None,
        };
        let mut files = ore_to_files(progress_bar, &ore, roms, tmp_directory.path()).await?;
        if ore.is_cd()? {
            let cue_romfile = files.remove(0);
            cue_romfile
                .as_cue_bin(files)?
                .to_chd(
                    progress_bar,
                    destination_directory,
                    cd_compression_algorithms,
                    cd_hunk_size,
                    parent_chd_romfile,
                )
                .await?;
        } else {
            files
                .remove(0)
                .as_iso()?
                .to_chd(
                    progress_bar,
                    destination_directory,
                    dvd_compression_algorithms,
                    dvd_hunk_size,
                    parent_chd_romfile,
                )
                .await?;
        }
    }

    // export archives
    for roms in archives.values() {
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

        // skip if not ISO, GDI, or CUE/BIN
        if roms.len() == 1 {
            if !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
                continue;
            }
        } else if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            let first_rom = roms.first().context("No ROMs found for GDI archive")?;
            let game = games_by_id
                .get(&first_rom.game_id)
                .context("Missing game for GDI archive")?;
            let parent_chd_romfile = match find_parent_chd_romfile_by_game(connection, game).await {
                Some(romfile) => Some(romfile.as_common(connection).await?),
                None => None,
            };
            let Some(extracted) = or_skip_game(
                progress_bar,
                archive_to_gdi(connection, progress_bar, roms, romfile, &tmp_directory).await,
            ) else {
                continue;
            };
            or_skip_game(
                progress_bar,
                extracted
                    .decoded
                    .inner
                    .to_chd_named(
                        progress_bar,
                        destination_directory,
                        &game.name,
                        cd_compression_algorithms,
                        cd_hunk_size,
                        parent_chd_romfile,
                    )
                    .await,
            );
            continue;
        } else {
            let is_cue_bin = roms
                .par_iter()
                .any(|rom| rom.name.ends_with(CUE_EXTENSION) || rom.name.ends_with(BIN_EXTENSION));
            if !is_cue_bin {
                continue;
            }
        }

        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let parent_chd_romfile = find_parent_chd_romfile_by_game(connection, game).await;

        let (cue_roms, bin_iso_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));

        let cue_romfile = match cue_roms.first() {
            Some(&cue_rom) => Some(
                romfile
                    .as_common(connection)
                    .await?
                    .as_archive(progress_bar, Some(cue_rom))
                    .await?
                    .first()
                    .unwrap()
                    .to_common(progress_bar, &tmp_directory.path())
                    .await?,
            ),
            None => None,
        };

        let mut bin_iso_romfiles: Vec<CommonRomfile> = vec![];
        for rom in bin_iso_roms {
            bin_iso_romfiles.push(
                romfile
                    .as_common(connection)
                    .await?
                    .as_archive(progress_bar, Some(rom))
                    .await?
                    .first()
                    .unwrap()
                    .to_common(progress_bar, &tmp_directory.path())
                    .await?,
            );
        }

        match cue_romfile {
            Some(cue_romfile) => {
                cue_romfile
                    .as_cue_bin(bin_iso_romfiles)?
                    .to_chd(
                        progress_bar,
                        destination_directory,
                        cd_compression_algorithms,
                        cd_hunk_size,
                        match parent_chd_romfile.as_ref() {
                            Some(romfile) => Some(romfile.as_common(connection).await.unwrap()),
                            None => None,
                        },
                    )
                    .await?
            }
            None => {
                bin_iso_romfiles
                    .pop()
                    .unwrap()
                    .as_iso()?
                    .to_chd(
                        progress_bar,
                        destination_directory,
                        dvd_compression_algorithms,
                        dvd_hunk_size,
                        match parent_chd_romfile.as_ref() {
                            Some(romfile) => Some(romfile.as_common(connection).await.unwrap()),
                            None => None,
                        },
                    )
                    .await?
            }
        };
    }

    // export CUE/BIN
    for roms in cue_bins.values() {
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let parent_chd_romfile = find_parent_chd_romfile_by_game(connection, game).await;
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
        cue_romfile
            .as_cue_bin(bin_romfiles)?
            .to_chd(
                progress_bar,
                destination_directory,
                cd_compression_algorithms,
                cd_hunk_size,
                match parent_chd_romfile.as_ref() {
                    Some(romfile) => Some(romfile.as_common(connection).await.unwrap()),
                    None => None,
                },
            )
            .await?;
    }

    // export loose GDIs
    for roms in gdis.values() {
        let Some(assembled) = or_skip_game(
            progress_bar,
            assemble_gdi(connection, &romfiles_by_id, roms).await,
        ) else {
            continue;
        };
        let game = games_by_id
            .get(&assembled.gdi_rom.game_id)
            .context("Missing game for GDI set")?;
        let parent_chd_romfile = match find_parent_chd_romfile_by_game(connection, game).await {
            Some(romfile) => Some(romfile.as_common(connection).await?),
            None => None,
        };
        or_skip_game(
            progress_bar,
            assembled
                .gdi
                .to_chd_named(
                    progress_bar,
                    destination_directory,
                    &game.name,
                    cd_compression_algorithms,
                    cd_hunk_size,
                    parent_chd_romfile,
                )
                .await,
        );
    }

    // export ISOs
    for roms in isos.values() {
        if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            print_warning(
                progress_bar,
                "GDI sets partly in a CHD are not exported to CHD, skipping",
            );
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile = find_parent_chd_romfile_by_game(connection, game).await;
        romfile
            .as_common(connection)
            .await?
            .as_iso()?
            .to_chd(
                progress_bar,
                destination_directory,
                dvd_compression_algorithms,
                dvd_hunk_size,
                match parent_chd_romfile.as_ref() {
                    Some(romfile) => Some(romfile.as_common(connection).await.unwrap()),
                    None => None,
                },
            )
            .await?;
    }

    // export CSOs
    for roms in csos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile = find_parent_chd_romfile_by_game(connection, game).await;
        romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .to_chd(
                progress_bar,
                destination_directory,
                dvd_compression_algorithms,
                dvd_hunk_size,
                match parent_chd_romfile.as_ref() {
                    Some(romfile) => Some(romfile.as_common(connection).await.unwrap()),
                    None => None,
                },
            )
            .await?;
    }

    // export ZSOs
    for roms in zsos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile = find_parent_chd_romfile_by_game(connection, game).await;
        romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .to_chd(
                progress_bar,
                destination_directory,
                dvd_compression_algorithms,
                dvd_hunk_size,
                match parent_chd_romfile.as_ref() {
                    Some(romfile) => Some(romfile.as_common(connection).await.unwrap()),
                    None => None,
                },
            )
            .await?;
    }

    // export CHDs
    for roms in chds.values() {
        let Some(partitioned) =
            or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
        else {
            continue;
        };
        let chd_path = partitioned.chd_romfile.as_common(connection).await?.path;
        let file_name = chd_path
            .file_name()
            .with_context(|| format!("CHD file \"{}\" has no file name", chd_path.display()))?;
        let destination = destination_directory.join(file_name);
        let is_gdi = partitioned.gdi_rom.is_some();
        let copied = if is_gdi {
            print_action(
                progress_bar,
                &format!("Copying to \"{}\"", destination.display()),
            );
            // whole or not at all: the run goes on after a copy that fails, so part of
            // a CHD would pass for an exported game
            tokio::task::spawn_blocking(move || replace_via_sibling(&chd_path, &destination))
                .await
                .context("File copy task failed")?
        } else {
            copy_file(progress_bar, &chd_path, &destination, false).await
        };
        or_skip_gdi_game(progress_bar, is_gdi, copied)?;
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
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition CHDs
    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition XSOs of either type
    let (xsos, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION, ZSO_EXTENSION]);

    // drop others
    drop(others);

    // export archives
    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory)
            .await?
            .inner
            .as_iso()?
            .to_xso(progress_bar, destination_directory, xso_type)
            .await?;
    }

    // export ISOs
    for roms in isos.values() {
        if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            print_warning(
                progress_bar,
                &format!(
                    "GDI sets are not exported to {}, skipping",
                    xso_type.extension().to_uppercase()
                ),
            );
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

    // export CHDs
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
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
) -> Result<()> {
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition CHDs before GDIs so already-converted GDI+CHD games are not misclassified
    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition CUE/BINs
    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    // partition GDIs (already in GDI format)
    let (gdis, others): (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) =
        others.into_iter().partition(|(_, roms)| {
            roms.iter().any(|rom| {
                rom.romfile_id
                    .and_then(|id| romfiles_by_id.get(&id))
                    .is_some_and(|rf| is_gdi_name(&rf.path))
            })
        });

    drop(others);

    // export archives containing GDI or CUE/BIN
    for roms in archives.values() {
        let mut romfiles: Vec<&Romfile> = roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();
        if romfiles.len() > 1 {
            bail!("Multiple archives found");
        }
        if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            let tmp_directory = create_tmp_directory(connection).await?;
            let romfile = romfiles.first().context("No archive romfile found")?;
            let first_rom = roms.first().context("No ROMs found for GDI archive")?;
            let game = games_by_id
                .get(&first_rom.game_id)
                .context("Missing game for GDI archive")?;
            let Some(extracted) = or_skip_game(
                progress_bar,
                archive_to_gdi(connection, progress_bar, roms, romfile, &tmp_directory).await,
            ) else {
                continue;
            };
            let game_dir = destination_directory.join(&game.name);
            create_directory(progress_bar, &game_dir, true).await?;
            extracted
                .decoded
                .inner
                .gdi_romfile
                .copy(progress_bar, &game_dir, false)
                .await?;
            for track_romfile in &extracted.decoded.inner.track_romfiles {
                track_romfile.copy(progress_bar, &game_dir, false).await?;
            }
        } else if roms.par_iter().any(|rom| rom.name.ends_with(CUE_EXTENSION)) {
            let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
                .iter()
                .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
            let tmp_directory = create_tmp_directory(connection).await?;
            let romfile = romfiles.first().unwrap();
            let cue_rom = cue_roms.first().unwrap();
            archive_to_cue_bin(
                connection,
                progress_bar,
                cue_rom,
                &bin_roms,
                romfile,
                &tmp_directory,
            )
            .await?
            .inner
            .to_gdi(progress_bar, destination_directory)
            .await?;
        }
    }

    // export CHDs
    for roms in chds.values() {
        let Some(partitioned) =
            or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
        else {
            continue;
        };
        let Some(chd_romfile) = or_skip_gdi_game(
            progress_bar,
            partitioned.gdi_rom.is_some(),
            romfile_as_chd(connection, partitioned.chd_romfile).await,
        )?
        else {
            continue;
        };

        // Only convert CD-type CHDs (Dreamcast games)
        if chd_romfile.chd_type == ChdType::Cd {
            if let Some(gdi_rom) = partitioned.gdi_rom {
                let first_chd_rom = partitioned
                    .chd_roms
                    .first()
                    .context("CHD has no associated ROMs")?;
                let game = games_by_id
                    .get(&first_chd_rom.game_id)
                    .context("Missing game for GDI CHD")?;
                let gdi_romfile_id = gdi_rom
                    .romfile_id
                    .with_context(|| format!("GDI ROM \"{}\" has no romfile", gdi_rom.name))?;
                let gdi_romfile = romfiles_by_id
                    .get(&gdi_romfile_id)
                    .with_context(|| format!("Missing romfile {gdi_romfile_id}"))?
                    .as_common(connection)
                    .await?;
                let Some(track_roms) = or_skip_game(
                    progress_bar,
                    order_gdi_track_roms(&partitioned.chd_roms, &gdi_romfile.path),
                ) else {
                    continue;
                };
                let game_dir = destination_directory.join(&game.name);
                let created_game_dir = !game_dir.exists();
                create_directory(progress_bar, &game_dir, true).await?;
                let Some(gdi_set) = or_skip_game(
                    progress_bar,
                    chd_romfile
                        .to_gdi(
                            progress_bar,
                            &game_dir,
                            Some(gdi_romfile),
                            &track_roms,
                            false,
                        )
                        .await,
                ) else {
                    if created_game_dir {
                        let _ = remove_directory(progress_bar, &game_dir, true).await;
                    }
                    continue;
                };
                gdi_set
                    .gdi_romfile
                    .copy(progress_bar, &game_dir, false)
                    .await?;
            } else {
                let tmp_directory = create_tmp_directory(connection).await?;
                let cue_romfile = match partitioned.cue_rom {
                    Some(cue_rom) => {
                        let cue_romfile_id = cue_rom.romfile_id.with_context(|| {
                            format!("CUE ROM \"{}\" has no romfile", cue_rom.name)
                        })?;
                        Some(
                            romfiles_by_id
                                .get(&cue_romfile_id)
                                .with_context(|| format!("Missing romfile {cue_romfile_id}"))?
                                .as_common(connection)
                                .await?,
                        )
                    }
                    None => None,
                };
                if cue_romfile.is_none() {
                    print_warning(progress_bar, "No CUE file found");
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
                        &partitioned.chd_roms,
                        false,
                    )
                    .await?
                    .to_gdi(progress_bar, destination_directory)
                    .await?;
            }
        }
    }

    // export CUE/BIN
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

    // copy existing GDI files into per-game subfolders (ignoring companion ROMs such as IP.BIN)
    for roms in gdis.values() {
        let Some(assembled) = or_skip_game(
            progress_bar,
            assemble_gdi(connection, &romfiles_by_id, roms).await,
        ) else {
            continue;
        };
        let game = games_by_id
            .get(&assembled.gdi_rom.game_id)
            .context("Missing game for GDI set")?;
        let game_dir = destination_directory.join(&game.name);
        create_directory(progress_bar, &game_dir, true).await?;
        assembled
            .gdi
            .gdi_romfile
            .copy(progress_bar, &game_dir, false)
            .await?;
        for track_romfile in &assembled.gdi.track_romfiles {
            track_romfile.copy(progress_bar, &game_dir, false).await?;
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
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition NSPs
    let (nsps, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSP_EXTENSION]);

    // drop others
    drop(others);

    // export archives
    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(NSP_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory)
            .await?
            .inner
            .as_nsp()?
            .to_nsz(progress_bar, destination_directory)
            .await?;
    }

    // export NSPs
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
    // partition OREs
    let (ores, others) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ORE_EXTENSION]);

    // drop others
    drop(others);

    // export OREs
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
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition RVZs
    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    // drop others
    drop(others);

    // export archives
    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory)
            .await?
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

    // export ISOs
    for roms in isos.values() {
        if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            print_warning(progress_bar, "GDI sets are not exported to RVZ, skipping");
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

    // export RVZs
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
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition RVZs
    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    // drop others
    drop(others);

    // export archives
    for roms in archives.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory)
            .await?
            .inner
            .as_iso()?
            .to_wbfs(progress_bar, destination_directory)
            .await?;
    }

    // export ISOs
    for roms in isos.values() {
        if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            print_warning(progress_bar, "GDI sets are not exported to WBFS, skipping");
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

    // export RVZs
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
        let wud = archive_to_common(connection, progress_bar, rom, romfile, &tmp_directory)
            .await?
            .inner;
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
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition CUE/BINs
    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    // partition CHDs
    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition CSOs
    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition ZSOs
    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition OREs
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

    // export archives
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
            romfile
                .as_common(connection)
                .await?
                .as_archive(progress_bar, Some(rom))
                .await?
                .first()
                .unwrap()
                .to_common(progress_bar, destination_directory)
                .await?;
        } else if roms.len() >= 2 && roms.par_iter().any(|rom| rom.name.ends_with(CUE_EXTENSION)) {
            let (mut cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
                .iter()
                .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
            let tmp_directory = create_tmp_directory(connection).await?;
            let romfile = romfiles.first().unwrap();
            let cue_rom = cue_roms.pop().unwrap();
            archive_to_cue_bin(
                connection,
                progress_bar,
                cue_rom,
                &bin_roms,
                romfile,
                &tmp_directory,
            )
            .await?
            .inner
            .to_iso(progress_bar, destination_directory)
            .await?;
        }
    }

    // export CUE/BIN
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

    // export CHDs
    for roms in chds.values() {
        if roms.len() > 2 {
            continue;
        }
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let mut romfiles: Vec<&Romfile> = bin_roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();
        if romfiles.len() > 1 {
            print_warning(progress_bar, "Multiple CHDs found, skipping");
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let romfile = romfiles.first().unwrap();
        let chd_romfile = romfile_as_chd(connection, romfile).await?;
        match chd_romfile.chd_type {
            ChdType::Cd => {
                let Some(cue_rom) = cue_roms.first() else {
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

    // export CSOs
    for roms in csos.values() {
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

    // export ZSOs
    for roms in zsos.values() {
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
        if roms.iter().any(|rom| is_gdi_name(&rom.name)) {
            print_warning(progress_bar, "GDI sets are not exported to ISO, skipping");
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
    // destinations written by this run, each with its source: games share one
    // flat directory unless they are arcade or NUS, so their ROMs of alike
    // name would overwrite each other
    let mut exported: HashMap<PathBuf, String> = HashMap::new();
    // ROMs are written one by one, rather than extracted or copied whole
    let staged = header_spec.is_some() || patching.is_some();
    let managed_paths = if staged {
        collect_managed_romfile_paths(connection).await?
    } else {
        HashSet::new()
    };

    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition CHDs
    let (chds, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);

    // partition CSOs
    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition NSZs
    let (nszs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSZ_EXTENSION]);

    // partition RVZs
    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    // partition WUXs
    let (wuxs, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[WUX_EXTENSION, WUA_EXTENSION]);

    // partition ZSOs
    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    // partition OREs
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
            remember_exported(
                &mut exported,
                destination_directory.join(&rom.name),
                &romfile.path,
            )?;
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
                if !export_stripped_original(
                    progress_bar,
                    &extracted_path,
                    &destination,
                    header_spec,
                    patching,
                    rom,
                    &managed_paths,
                )
                .await?
                {
                    exported.remove(&destination);
                }
            }
        } else {
            ore_to_files(progress_bar, &ore, roms, destination_directory).await?;
        }
    }

    // export archives
    for roms in archives.values() {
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
        // a NUS title's or GDI set's files, named alike across games, in a folder of their own
        let nus_title = roms.iter().any(|rom| is_tmd_name(&rom.name));
        let gdi_game = roms.iter().any(|rom| is_gdi_name(&rom.name));
        let roms: Vec<&Rom> = roms
            .iter()
            .filter(|rom| rom.romfile_id.unwrap() == romfile.id)
            .collect();
        // extracted there first: a merged arcade set can file a ROM under `<clone>/`
        let tmp_directory = create_tmp_directory(connection).await?;
        let common_romfile = romfile.as_common(connection).await?;
        let archive_type = archive_type_of(&common_romfile.path)?;
        let entries = parse_archive_entries(&common_romfile.path).await?;
        let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
        let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
        let mut hash_cache = ArchiveHashCache::new(false, need_md5, need_sha1);
        for rom in &roms {
            let game = games_by_id.get(&rom.game_id).unwrap();
            let destination_directory = if system.arcade || nus_title || gdi_game {
                destination_directory.join(&game.name)
            } else {
                destination_directory.clone()
            };
            create_directory(progress_bar, &destination_directory, true).await?;
            // the ROMs are extracted flat: two games of a like ROM name
            // would have the second extraction overwrite the first
            remember_exported(
                &mut exported,
                destination_directory.join(&rom.name),
                &romfile.path,
            )?;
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
            let target_path = destination_directory.join(&rom.name);
            if staged {
                if !export_stripped_original(
                    progress_bar,
                    &extracted.path,
                    &target_path,
                    header_spec,
                    patching,
                    rom,
                    &managed_paths,
                )
                .await?
                {
                    exported.remove(&target_path);
                }
                extracted.delete(progress_bar, true).await?;
            } else {
                extracted.rename(progress_bar, &target_path, true).await?;
            }
        }
    }

    // export CHDs
    for roms in chds.values() {
        let Some(partitioned) =
            or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
        else {
            continue;
        };
        let first_chd_rom = partitioned
            .chd_roms
            .first()
            .context("CHD has no associated ROMs")?;
        let romfile = partitioned.chd_romfile;
        // the discs come out under the CHD's library name, changed to the
        // target extension: alike names across games would overwrite
        let chd_name = Path::new(&romfile.path).file_name().unwrap();
        let Some(chd_romfile) = or_skip_gdi_game(
            progress_bar,
            partitioned.gdi_rom.is_some(),
            romfile_as_chd(connection, romfile).await,
        )?
        else {
            continue;
        };
        // the companions of a GDI game whose CHD is its CD are exported with it, any other
        // ROM beside a CHD would be left out
        if (partitioned.gdi_rom.is_none() || chd_romfile.chd_type != ChdType::Cd)
            && !partitioned.extra_roms.is_empty()
        {
            print_warning(progress_bar, "ROMs beside the CHD, skipping");
            continue;
        }
        match chd_romfile.chd_type {
            ChdType::Cd => {
                if let Some(gdi_rom) = partitioned.gdi_rom {
                    let game = games_by_id
                        .get(&first_chd_rom.game_id)
                        .context("Missing game for GDI CHD")?;

                    let gdi_romfile_id = gdi_rom
                        .romfile_id
                        .with_context(|| format!("GDI ROM \"{}\" has no romfile", gdi_rom.name))?;
                    let gdi_romfile = romfiles_by_id
                        .get(&gdi_romfile_id)
                        .with_context(|| format!("Missing romfile {gdi_romfile_id}"))?
                        .as_common(connection)
                        .await?;
                    let gdi_file_name = gdi_romfile.path.file_name().with_context(|| {
                        format!(
                            "GDI file \"{}\" has no file name",
                            gdi_romfile.path.display()
                        )
                    })?;
                    let Some(track_roms) = or_skip_game(
                        progress_bar,
                        order_gdi_track_roms(&partitioned.chd_roms, &gdi_romfile.path),
                    ) else {
                        continue;
                    };

                    let Some(extra_romfiles) = or_skip_game(
                        progress_bar,
                        companion_romfiles(connection, &romfiles_by_id, &partitioned.extra_roms)
                            .await,
                    ) else {
                        continue;
                    };

                    let game_dir = destination_directory.join(&game.name);
                    for track_rom in &track_roms {
                        remember_exported(
                            &mut exported,
                            game_dir.join(&track_rom.name),
                            &romfile.path,
                        )?;
                    }
                    remember_exported(&mut exported, game_dir.join(gdi_file_name), &romfile.path)?;
                    for extra_romfile in &extra_romfiles {
                        let extra_file_name =
                            extra_romfile.path.file_name().with_context(|| {
                                format!(
                                    "Extra ROM file \"{}\" has no file name",
                                    extra_romfile.path.display()
                                )
                            })?;
                        remember_exported(
                            &mut exported,
                            game_dir.join(extra_file_name),
                            &romfile.path,
                        )?;
                    }

                    let created_game_dir = !game_dir.exists();
                    create_directory(progress_bar, &game_dir, true).await?;

                    let Some(gdi_set) = or_skip_game(
                        progress_bar,
                        chd_romfile
                            .to_gdi(
                                progress_bar,
                                &game_dir,
                                Some(gdi_romfile),
                                &track_roms,
                                false,
                            )
                            .await,
                    ) else {
                        if created_game_dir {
                            let _ = remove_directory(progress_bar, &game_dir, true).await;
                        }
                        exported.retain(|_, source| source != &romfile.path);
                        continue;
                    };
                    if !patch_files(
                        progress_bar,
                        &gdi_set.track_romfiles,
                        &track_roms,
                        patching,
                        &managed_paths,
                    )
                    .await?
                    {
                        for track_romfile in &gdi_set.track_romfiles {
                            std::fs::remove_file(&track_romfile.path).ok();
                        }
                        if created_game_dir {
                            let _ = remove_directory(progress_bar, &game_dir, true).await;
                        }
                        exported.retain(|_, source| source != &romfile.path);
                        continue;
                    }
                    gdi_set
                        .gdi_romfile
                        .copy(progress_bar, &game_dir, false)
                        .await?;
                    for extra_romfile in &extra_romfiles {
                        extra_romfile.copy(progress_bar, &game_dir, false).await?;
                    }
                } else {
                    let cue_romfile = match partitioned.cue_rom {
                        Some(cue_rom) => {
                            let cue_romfile_id = cue_rom.romfile_id.with_context(|| {
                                format!("CUE ROM \"{}\" has no romfile", cue_rom.name)
                            })?;
                            Some(
                                romfiles_by_id
                                    .get(&cue_romfile_id)
                                    .with_context(|| format!("Missing romfile {cue_romfile_id}"))?
                                    .as_common(connection)
                                    .await?,
                            )
                        }
                        None => None,
                    };
                    // split tracks come out under the DAT names they have, the
                    // rest under a numbered template, and the sheet under its
                    // library name, or hidden under the CHD's when the game has
                    // none: alike names across games would overwrite
                    if chd_romfile.track_count > 1 {
                        let tracks = destination_directory
                            .join(chd_name)
                            .with_extension(format!("%t.{}", BIN_EXTENSION))
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .into_owned();
                        for index in 0..chd_romfile.track_count {
                            remember_exported(
                                &mut exported,
                                destination_directory.join(match partitioned.chd_roms.get(index) {
                                    Some(rom) => rom.name.clone(),
                                    None => tracks.replace("%t", &(index + 1).to_string()),
                                }),
                                &romfile.path,
                            )?;
                        }
                    } else {
                        remember_exported(
                            &mut exported,
                            destination_directory
                                .join(chd_name)
                                .with_extension(BIN_EXTENSION),
                            &romfile.path,
                        )?;
                    }
                    remember_exported(
                        &mut exported,
                        match &cue_romfile {
                            Some(cue) => destination_directory.join(cue.path.file_name().unwrap()),
                            None => destination_directory
                                .join(format!(".{}", chd_name.to_string_lossy()))
                                .with_extension(CUE_EXTENSION),
                        },
                        &romfile.path,
                    )?;
                    let cue_bin_romfile = chd_romfile
                        .to_cue_bin(
                            progress_bar,
                            destination_directory,
                            cue_romfile,
                            &partitioned.chd_roms,
                            false,
                        )
                        .await?;
                    if !patch_files(
                        progress_bar,
                        &cue_bin_romfile.bin_romfiles,
                        &partitioned.chd_roms,
                        patching,
                        &managed_paths,
                    )
                    .await?
                    {
                        // a disc missing a track is no disc: none of it is left,
                        // its sheet not copied over the tracks
                        for bin_romfile in &cue_bin_romfile.bin_romfiles {
                            std::fs::remove_file(&bin_romfile.path).ok();
                        }
                        exported.retain(|_, source| source != &romfile.path);
                        continue;
                    }
                    cue_bin_romfile
                        .cue_romfile
                        .copy(progress_bar, &destination_directory, false)
                        .await?;
                }
            }
            ChdType::Dvd => {
                remember_exported(
                    &mut exported,
                    destination_directory
                        .join(chd_name)
                        .with_extension(ISO_EXTENSION),
                    &romfile.path,
                )?;
                let romfile = chd_romfile
                    .to_iso(progress_bar, destination_directory)
                    .await?
                    .romfile;
                if !patch_file(
                    progress_bar,
                    &romfile.path,
                    first_chd_rom,
                    patching,
                    &managed_paths,
                )
                .await?
                {
                    exported.remove(&romfile.path);
                }
            }
            ChdType::Hd => {
                remember_exported(
                    &mut exported,
                    destination_directory
                        .join(chd_name)
                        .with_extension(RDSK_EXTENSION),
                    &romfile.path,
                )?;
                let romfile = chd_romfile
                    .to_rdsk(progress_bar, destination_directory)
                    .await?
                    .romfile;
                if !patch_file(
                    progress_bar,
                    &romfile.path,
                    first_chd_rom,
                    patching,
                    &managed_paths,
                )
                .await?
                {
                    exported.remove(&romfile.path);
                }
            }
            ChdType::Ld => {
                remember_exported(
                    &mut exported,
                    destination_directory
                        .join(chd_name)
                        .with_extension(RIFF_EXTENSION),
                    &romfile.path,
                )?;
                let romfile = chd_romfile
                    .to_riff(progress_bar, destination_directory)
                    .await?
                    .romfile;
                if !patch_file(
                    progress_bar,
                    &romfile.path,
                    first_chd_rom,
                    patching,
                    &managed_paths,
                )
                .await?
                {
                    exported.remove(&romfile.path);
                }
            }
        }
    }

    // export CSOs
    for roms in csos.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        // the iso comes out under the library name: an alike name across
        // games would overwrite
        remember_exported(
            &mut exported,
            destination_directory
                .join(Path::new(&romfile.path).file_name().unwrap())
                .with_extension(ISO_EXTENSION),
            &romfile.path,
        )?;
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, destination_directory)
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            exported.remove(&romfile.path);
        }
    }

    // export NSZs
    for roms in nszs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        // the nsp comes out under the library name: an alike name across
        // games would overwrite
        remember_exported(
            &mut exported,
            destination_directory
                .join(Path::new(&romfile.path).file_name().unwrap())
                .with_extension(NSP_EXTENSION),
            &romfile.path,
        )?;
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_nsz()?
            .to_nsp(progress_bar, destination_directory)
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            exported.remove(&romfile.path);
        }
    }

    // export RVZs
    for roms in rvzs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        // the iso comes out under the library name: an alike name across
        // games would overwrite
        remember_exported(
            &mut exported,
            destination_directory
                .join(Path::new(&romfile.path).file_name().unwrap())
                .with_extension(ISO_EXTENSION),
            &romfile.path,
        )?;
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_rvz()?
            .to_iso(progress_bar, destination_directory)
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            exported.remove(&romfile.path);
        }
    }

    // export WUXs and WUAs, to the WUD named as the DAT names it
    for roms in wuxs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        // the disc comes out under the ROM's very name: two games of a like
        // name would overwrite each other
        remember_exported(
            &mut exported,
            destination_directory.join(&rom.name),
            &romfile.path,
        )?;
        let source = romfile.as_common(connection).await?;
        let romfile = disc_to_wud(progress_bar, source, &destination_directory.join(&rom.name))
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            exported.remove(&romfile.path);
        }
    }

    // export ZSOs
    for roms in zsos.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        // the iso comes out under the library name: an alike name across
        // games would overwrite
        remember_exported(
            &mut exported,
            destination_directory
                .join(Path::new(&romfile.path).file_name().unwrap())
                .with_extension(ISO_EXTENSION),
            &romfile.path,
        )?;
        let romfile = romfile
            .as_common(connection)
            .await?
            .as_xso()
            .await?
            .to_iso(progress_bar, destination_directory)
            .await?
            .romfile;
        if !patch_file(progress_bar, &romfile.path, rom, patching, &managed_paths).await? {
            exported.remove(&romfile.path);
        }
    }

    // export others
    for (game_id, roms) in others {
        // a NUS title's or GDI set's files, named alike across games, in a folder of their own
        let game = games_by_id.get(&game_id).unwrap();
        let nus_title = is_nus_title(connection, game).await;
        let gdi_game = roms.iter().any(|rom| is_gdi_name(&rom.name));
        let destination_directory = if nus_title || gdi_game {
            let directory = destination_directory.join(&game.name);
            create_directory(progress_bar, &directory, true).await?;
            directory
        } else {
            destination_directory.clone()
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
            remember_exported(&mut exported, target_path.clone(), &romfile.path)?;
            if staged {
                if !export_stripped_original(
                    progress_bar,
                    &path,
                    &target_path,
                    header_spec,
                    patching,
                    &rom,
                    &managed_paths,
                )
                .await?
                {
                    exported.remove(&target_path);
                }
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
