use super::archive;
use super::archive::{
    ArchiveCompression, ArchiveFile, ArchiveRomfile, AsArchive, ToArchive, resolve_rom_entry,
};
use super::chd::{AsRdsk, AsRiff, ChdRomfile, ChdType, ToChd, ToRdsk, ToRiff, find_gdi_rom};
use super::common::*;
use super::config::*;
use super::database::*;
use super::generate_playlists::DISC_REGEX;
use super::import_dats::get_cue_file_names;
use super::mimetype::*;
use super::model::*;
use super::nsz::{AsNsp, AsNsz, ToNsp, ToNsz};
use super::ore::{
    AsOre, OreCompressionAlgorithm, OreProfile, OreRomfile, StoreSink, ToOre, by_ore,
    cartridge_platform, psn_to_ore, recount_store, rom_set_to_ore, store_settings_system_id,
    sync_store, system_store, wiiu_to_ore,
};
use super::progress::*;
use super::prompt::*;
use super::ps3;
use super::psv::AsPsv;
use super::rvz::{AsRvz, RvzCompressionAlgorithm, ToRvz};
use super::transcode::*;
use super::util::*;
use super::wux::{AsWua, AsWud, ToWux, disc_to_wud, is_tmd_name, stored_ticket};
use super::xso::{AsXso, ToXso, XsoType};
use anyhow::{Context, Result, bail};
use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indexmap::map::IndexMap;
use indicatif::{HumanBytes, ProgressBar};
use rayon::prelude::*;
use sqlx::Transaction;
use sqlx::sqlite::{Sqlite, SqliteConnection};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::mem::drop;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tempfile::TempPath;
use walkdir::WalkDir;

pub const ALL_FORMATS: &[&str] = &[
    "ORIGINAL", "7Z", "CHD", "CSO", "JB", "NSZ", "ORE", "RVZ", "WUX", "ZIP", "ZSO",
];
pub const ARCADE_FORMATS: &[&str] = &["ORIGINAL", "ZIP"];

/// Whether `format` can be used for `system` at all, regardless of installed
/// tools: arcade sets only ever ship as loose files or ZIPs.
pub fn format_supported_for_system(system: &System, format: &str) -> bool {
    !system.arcade || ARCADE_FORMATS.contains(&format)
}

/// Whether `format` is one oxyromon converts to; all are built in.
fn format_available(format: &str) -> bool {
    matches!(
        format,
        "7Z" | "CHD" | "CSO" | "JB" | "NSZ" | "ORE" | "ORIGINAL" | "RVZ" | "WUX" | "ZIP" | "ZSO"
    )
}

/// Options shared by every caller of [`convert_system`].
#[derive(Clone, Copy)]
pub struct ConvertOpts {
    pub recompress: bool,
    pub diff: bool,
    pub check: bool,
    pub prompt_for_parents: bool,
}

/// Convert the given games of one system to `format`, loading the per-format
/// settings for that system. Shared by `convert-roms` and the auto-conversion
/// pass of `import-roms`.
pub fn subcommand() -> Command {
    Command::new("convert-roms")
        .about("Convert ROM files between common formats")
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
            Arg::new("ALL")
                .short('a')
                .long("all")
                .help("Convert all systems/games")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("RECOMPRESS")
                .short('r')
                .long("recompress")
                .help("Force conversion even if already in the selected format")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("DIFF")
                .short('d')
                .long("diff")
                .help("Print size differences")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("NO_CHECK")
                .long("no-check")
                .help("Skip the integrity check that runs after conversion by default")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("PARENTS")
                .short('p')
                .long("parents")
                .help("Prompt for CHD parents")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("SAVE")
                .short('S')
                .long("save")
                .help("Persist the format as the systems' preferred format (PREFER_FORMAT)")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

pub async fn convert_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: System,
    format: &str,
    games: Vec<Game>,
    opts: &ConvertOpts,
) -> Result<()> {
    print_header(progress_bar, &format!("Processing \"{}\"", system.name));

    if !format_available(format) {
        return Ok(());
    }

    if !format_supported_for_system(&system, format) {
        print_warning(
            progress_bar,
            &format!("Only {:?} are supported for arcade systems", ARCADE_FORMATS),
        );
        return Ok(());
    }

    let &ConvertOpts {
        recompress,
        diff,
        check,
        prompt_for_parents,
    } = opts;

    // A DAT that declares a header hashes its ROMs without it
    let header = find_header_by_system_id(connection, system.id).await;

    // PS3 games with an IRD, whose files are not the DAT's own ROMs
    let jbfolder_game_ids: Vec<i64> = games
        .iter()
        .filter(|game| game.jbfolder)
        .map(|game| game.id)
        .collect();

    // A JB folder goes to ORE as the ISO it rebuilds, checked against the
    // DAT, which then converts as any other
    if format == "ORE" && !jbfolder_game_ids.is_empty() {
        ps3::jbfolders_to_isos(connection, progress_bar, &system, &jbfolder_game_ids).await?;
    }

    let (mut roms_by_game_id, games_by_id, romfiles_by_id) =
        load_rom_data(connection, games, true).await;

    // to ORIGINAL, each game takes its ROMs out of an archive it shares
    if format != "ORIGINAL" {
        skip_shared_archives(
            connection,
            progress_bar,
            format,
            recompress,
            &games_by_id,
            &mut roms_by_game_id,
            &romfiles_by_id,
        )
        .await;
    }

    match format {
        "ORIGINAL" => {
            to_original(
                connection,
                progress_bar,
                &system,
                roms_by_game_id,
                romfiles_by_id,
                check,
                &header,
            )
            .await?;
            ps3::jbfolders_to_isos(connection, progress_bar, &system, &jbfolder_game_ids).await?
        }
        "JB" => {
            ps3::isos_to_jbfolders(connection, progress_bar, &system, &jbfolder_game_ids).await?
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
                &system,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                archive::ArchiveType::Sevenzip,
                recompress,
                diff,
                check,
                &header,
                &compression,
                solid,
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
                &system,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                archive::ArchiveType::Zip,
                recompress,
                diff,
                check,
                &header,
                &compression,
                false,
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
            let hd_compression_algorithms =
                get_list(connection, "CHD_HD_COMPRESSION_ALGORITHMS", Some(system.id)).await;
            let hd_hunk_size = get_integer(connection, "CHD_HD_HUNK_SIZE", Some(system.id)).await;
            let ld_compression_algorithms =
                get_list(connection, "CHD_LD_COMPRESSION_ALGORITHMS", Some(system.id)).await;
            let ld_hunk_size = get_integer(connection, "CHD_LD_HUNK_SIZE", Some(system.id)).await;
            let parents = get_bool(connection, "CHD_PARENTS", Some(system.id)).await;
            to_chd(
                connection,
                progress_bar,
                games_by_id,
                roms_by_game_id,
                romfiles_by_id,
                recompress,
                diff,
                check,
                &header,
                &cd_compression_algorithms,
                &cd_hunk_size,
                &dvd_compression_algorithms,
                &dvd_hunk_size,
                &hd_compression_algorithms,
                &hd_hunk_size,
                &ld_compression_algorithms,
                &ld_hunk_size,
                parents,
                prompt_for_parents,
            )
            .await?
        }
        "CSO" => {
            to_xso(
                connection,
                progress_bar,
                roms_by_game_id,
                romfiles_by_id,
                recompress,
                diff,
                check,
                &header,
                XsoType::Cso,
            )
            .await?
        }
        "NSZ" => {
            to_nsz(
                connection,
                progress_bar,
                roms_by_game_id,
                romfiles_by_id,
                recompress,
                diff,
                check,
                &header,
            )
            .await?
        }
        "ORE" => {
            let compression_algorithm = OreCompressionAlgorithm::from_str(
                &get_string(connection, "ORE_COMPRESSION_ALGORITHM", Some(system.id))
                    .await
                    .unwrap(),
            )
            .unwrap();
            // the store's, which a grouped subsystem shares with its base
            let settings_id = store_settings_system_id(connection, &system).await?;
            let profile = OreProfile::from_str(
                &get_string(connection, "ORE_PROFILE", Some(settings_id))
                    .await
                    .unwrap(),
            )
            .unwrap();
            let game_ids: Vec<i64> = roms_by_game_id.keys().copied().collect();
            let mut sink = StoreSink::open(connection, &system).await?;
            to_ore(
                connection,
                progress_bar,
                roms_by_game_id,
                romfiles_by_id,
                recompress,
                diff,
                check,
                &header,
                &compression_algorithm,
                &profile,
                cartridge_platform(&system),
                sink.as_mut(),
            )
            .await?;
            // Then into the system's store, or out of it, what was not
            // written there already, or out of it, as it says
            let romfile_ids: Vec<i64> = find_roms_with_romfile_by_game_ids(connection, &game_ids)
                .await
                .iter()
                .filter_map(|rom| rom.romfile_id)
                .collect::<std::collections::HashSet<i64>>()
                .into_iter()
                .collect();
            let romfiles = find_romfiles_by_ids(connection, &romfile_ids).await;
            sync_store(
                connection,
                progress_bar,
                &system,
                &romfiles,
                &compression_algorithm,
                &profile,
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
                roms_by_game_id,
                romfiles_by_id,
                recompress,
                diff,
                check,
                &header,
                &compression_algorithm,
                compression_level,
                block_size,
            )
            .await?
        }
        "WUX" => {
            to_wux(
                connection,
                progress_bar,
                roms_by_game_id,
                romfiles_by_id,
                diff,
                check,
                &header,
            )
            .await?
        }
        "ZSO" => {
            to_xso(
                connection,
                progress_bar,
                roms_by_game_id,
                romfiles_by_id,
                recompress,
                diff,
                check,
                &header,
                XsoType::Zso,
            )
            .await?
        }
        _ => bail!("Not supported"),
    }

    // Converted out of ORE, or out of the store, its last game gone
    recount_store(progress_bar, &system_store(connection, &system).await?).await?;

    print_separator(progress_bar);

    Ok(())
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let systems = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => resolve_systems_by_name_like(connection, system_names).await?,
        None => prompt_for_systems(connection, None, false, false, matches.get_flag("ALL")).await?,
    };
    let format = match matches.get_one::<String>("FORMAT") {
        Some(format) => format.as_str().to_owned(),
        None => ALL_FORMATS
            .get(select(ALL_FORMATS, "Please select a format", None, None)?)
            .map(|&s| s.to_owned())
            .unwrap(),
    };
    let opts = ConvertOpts {
        recompress: matches.get_flag("RECOMPRESS"),
        diff: matches.get_flag("DIFF"),
        check: !matches.get_flag("NO_CHECK"),
        prompt_for_parents: matches.get_flag("PARENTS"),
    };
    let save = matches.get_flag("SAVE");

    if !format_available(&format) {
        return Ok(());
    }

    for system in systems {
        let games = select_games(connection, matches, system.id).await?;

        if games.is_empty() {
            print_no_matching_games(connection, progress_bar, matches, system.id).await;
            continue;
        }

        let system_id = system.id;
        convert_system(connection, progress_bar, system, &format, games, &opts).await?;

        if save {
            set_string(connection, "PREFER_FORMAT", &format, Some(system_id)).await;
        }
    }

    Ok(())
}

/// Takes out of `roms_by_game_id`, with a warning, the games whose archive also
/// holds other ROMs, as a merged arcade set's does: the conversion of a game
/// replaces its archive with a file of that game's ROMs alone.
async fn skip_shared_archives(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    format: &str,
    recompress: bool,
    games_by_id: &HashMap<i64, Game>,
    roms_by_game_id: &mut IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
) {
    let mut skipped_game_ids: HashSet<i64> = HashSet::new();
    for (game_id, roms) in roms_by_game_id.iter() {
        let game_name = &games_by_id[game_id].name;
        let romfile_ids: HashSet<i64> = roms.iter().filter_map(|rom| rom.romfile_id).collect();
        for romfile_id in romfile_ids {
            let path = &romfiles_by_id[&romfile_id].path;
            let is_archive = path.ends_with(SEVENZIP_EXTENSION) || path.ends_with(ZIP_EXTENSION);
            // one already in the format is only touched to recompress it
            if !is_archive || !recompress && path.ends_with(&format.to_lowercase()) {
                continue;
            }
            // a ROM that another game has too is in the new file as well
            let is_same = |rom: &Rom, other: &Rom| {
                (&rom.name, rom.size, &rom.crc, &rom.md5, &rom.sha1)
                    == (&other.name, other.size, &other.crc, &other.md5, &other.sha1)
            };
            let holds_others = find_roms_by_romfile_id(connection, romfile_id)
                .await
                .iter()
                .any(|other| !roms.iter().any(|rom| is_same(rom, other)));
            if holds_others {
                print_warning(
                    progress_bar,
                    &format!(
                        "Converting \"{game_name}\" to {format} would lose the other ROMs in \"{path}\", skipping"
                    ),
                );
                skipped_game_ids.insert(*game_id);
            }
        }
    }
    roms_by_game_id.retain(|game_id, _| !skipped_game_ids.contains(game_id));
}

/// The files of the archive at `path` that hold `roms`, in the same order, or none,
/// once a warning is shown, when one is not found. Their names alone don't tell: a merged
/// arcade set files a clone's ROM under `<clone>/` when its parent has another
/// one of that name.
async fn find_archived_roms<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    archive_romfiles: &'a [ArchiveRomfile],
    roms: &[&Rom],
    game: &Game,
) -> Option<Vec<&'a ArchiveRomfile>> {
    let entries: Vec<(String, u64, String)> = archive_romfiles
        .iter()
        .map(|file| (file.path.clone(), file.size, file.crc.clone()))
        .collect();
    let mut found = vec![];
    for rom in roms {
        let entry = resolve_rom_entry(
            connection,
            progress_bar,
            path,
            &entries,
            rom,
            Some(&game.name),
        )
        .await;
        let (path, ..) = or_skip_game(progress_bar, entry)?;
        found.push(archive_romfiles.iter().find(|file| file.path == path)?);
    }
    Some(found)
}

/// Extracts `archived_rom`, the file of an archive that holds `rom`, to `directory`
/// under the ROM's name.
async fn extract_rom(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    archived_rom: &ArchiveRomfile,
    rom: &Rom,
    directory: &Path,
) -> Result<CommonRomfile> {
    if archived_rom.path == rom.name {
        return archived_rom.to_common(progress_bar, &directory).await;
    }
    // out of the folder it has in the archive
    let tmp_directory = create_tmp_directory(connection).await?;
    archived_rom
        .to_common(progress_bar, &tmp_directory.path())
        .await?
        .rename(progress_bar, &directory.join(&rom.name), true)
        .await
}

/// Whether the archive of `romfile`, of so many `entries`, holds files of other games
/// than the one that has `roms` ROMs in it, which then go in a folder of the game's
/// name. `shared_archive_ids` has those found to: the games already converted are no
/// longer linked to the archive, but it still has their files, more than this game's
/// unless this one lists them all too.
async fn is_shared_archive(
    connection: &mut SqliteConnection,
    romfile: &Romfile,
    entries: usize,
    roms: usize,
    shared_archive_ids: &mut HashSet<i64>,
) -> bool {
    let is_shared = entries > roms
        || shared_archive_ids.contains(&romfile.id)
        || find_roms_by_romfile_id(connection, romfile.id).await.len() > roms;
    if is_shared {
        shared_archive_ids.insert(romfile.id);
    }
    is_shared
}

#[allow(clippy::too_many_arguments)]
async fn to_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    archive_type: archive::ArchiveType,
    recompress: bool,
    diff: bool,
    check: bool,
    header: &Option<Header>,
    compression: &ArchiveCompression,
    solid: bool,
) -> Result<()> {
    // partition CHDs
    let (mut chds, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[CHD_EXTENSION]);
    // make sure children are converted before parents
    let lineage = ChdLineage::load(connection, &chds, &romfiles_by_id).await?;
    lineage.sort(&mut chds);

    // partition CSOs
    let (csos, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition NSZs
    let (nszs, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[NSZ_EXTENSION]);

    // partition OREs
    let (ores, roms_by_game_id) =
        partition_games_by_extensions(roms_by_game_id, &romfiles_by_id, &[ORE_EXTENSION]);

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

    // partition archives
    let (archives, mut roms_by_game_id) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[SEVENZIP_EXTENSION, ZIP_EXTENSION],
    );

    // a PS Vita card's image behind a PSV or VCI header is no original to
    // archive under its image's name; a BlackFin dump, also a .psv, is
    roms_by_game_id.retain(|_, roms| {
        roms.iter().all(|rom| {
            let path = Path::new(&romfiles_by_id[&rom.romfile_id.unwrap()].path);
            let extension = path.extension().and_then(|extension| extension.to_str());
            !matches!(extension, Some(PSV_EXTENSION | VCI_EXTENSION))
                || Path::new(&rom.name).extension().and_then(|e| e.to_str()) == extension
        })
    });

    // convert CHDs
    for roms in chds.values() {
        // leave arcade CHDs untouched
        if roms.iter().any(|rom| rom.disk) {
            continue;
        }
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
        let game = games_by_id.get(&bin_roms.first().unwrap().game_id).unwrap();
        if !find_romfiles_by_parent_id(connection, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let chd_romfile = romfile_as_chd(connection, romfile).await?;
        match chd_romfile.chd_type {
            ChdType::Cd => {
                let Some(cue_rom) = cue_rom_or_skip(progress_bar, cue_rom, romfile) else {
                    continue;
                };
                let cue_romfile = romfiles_by_id
                    .get(&cue_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(connection)
                    .await?;
                let cue_bin_romfile = chd_romfile
                    .to_cue_bin(
                        progress_bar,
                        &tmp_directory.path(),
                        Some(cue_romfile),
                        &bin_roms,
                        true,
                    )
                    .await?;

                let mut archive_romfiles: Vec<ArchiveRomfile> = vec![];
                let archive_romfile = cue_bin_romfile
                    .cue_romfile
                    .to_archive(
                        progress_bar,
                        &cue_bin_romfile.cue_romfile.path.parent().unwrap(),
                        &chd_romfile.romfile.path.parent().unwrap(),
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
                archive_romfiles.push(archive_romfile);

                for bin_romfile in cue_bin_romfile.bin_romfiles {
                    let archive_romfile = bin_romfile
                        .to_archive(
                            progress_bar,
                            &tmp_directory.path(),
                            &chd_romfile.romfile.path.parent().unwrap(),
                            &game.name,
                            &archive_type,
                            compression,
                            solid,
                        )
                        .await?;
                    archive_romfiles.push(archive_romfile);
                }

                if check {
                    let mut error = false;
                    let roms = [&[cue_rom], bin_roms.as_slice()].concat();
                    for (archive_romfile, rom) in archive_romfiles.iter().zip(roms) {
                        if archive_romfile
                            .check(connection, progress_bar, header, &[rom])
                            .await
                            .is_err()
                        {
                            error = true;
                            break;
                        }
                    }
                    if error {
                        print_error(progress_bar, "Integrity check failed, reverting conversion");
                        archive_romfiles
                            .first()
                            .unwrap()
                            .romfile
                            .delete(progress_bar, false)
                            .await?;
                        continue;
                    }
                }

                if diff {
                    print_diff(
                        connection,
                        progress_bar,
                        &roms.iter().collect::<Vec<&Rom>>(),
                        &[&cue_bin_romfile.cue_romfile, &chd_romfile.romfile],
                        &[&archive_romfiles.first().unwrap().romfile],
                    )
                    .await?;
                }

                let mut transaction = begin_immediate_transaction(connection).await;
                archive_romfiles
                    .first()
                    .unwrap()
                    .romfile
                    .update(&mut transaction, progress_bar, romfile.id)
                    .await?;
                update_romfile_parent(&mut transaction, romfile.id, None).await;
                update_rom_romfile(&mut transaction, cue_rom.id, Some(romfile.id)).await;
                delete_romfile_by_id(&mut transaction, cue_rom.romfile_id.unwrap()).await;

                Leftovers::of(&[&cue_bin_romfile.cue_romfile, &chd_romfile.romfile])
                    .commit_then_delete(transaction, progress_bar)
                    .await?;
            }
            ChdType::Dvd | ChdType::Hd | ChdType::Ld => {
                let extracted = match chd_romfile.chd_type {
                    ChdType::Dvd => {
                        chd_romfile
                            .to_iso(progress_bar, &tmp_directory.path())
                            .await?
                            .romfile
                    }
                    ChdType::Hd => {
                        chd_romfile
                            .to_rdsk(progress_bar, &tmp_directory.path())
                            .await?
                            .romfile
                    }
                    ChdType::Ld => {
                        chd_romfile
                            .to_riff(progress_bar, &tmp_directory.path())
                            .await?
                            .romfile
                    }
                    ChdType::Cd => unreachable!(),
                };
                image_to_archive(
                    connection,
                    progress_bar,
                    &chd_romfile.romfile,
                    &extracted,
                    tmp_directory.path(),
                    game,
                    roms,
                    bin_roms.first().unwrap(),
                    romfile.id,
                    &archive_type,
                    compression,
                    solid,
                    check,
                    header,
                    diff,
                )
                .await?;
            }
        }
    }

    // convert CSOs
    for roms in csos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = xso_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
        image_to_archive(
            connection,
            progress_bar,
            &decoded.source,
            &decoded.inner.romfile,
            tmp_directory.path(),
            game,
            roms,
            rom,
            romfile.id,
            &archive_type,
            compression,
            solid,
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert NSZs
    for roms in nszs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = nsz_to_nsp(connection, progress_bar, romfile, &tmp_directory).await?;
        image_to_archive(
            connection,
            progress_bar,
            &decoded.source,
            &decoded.inner.romfile,
            tmp_directory.path(),
            game,
            roms,
            rom,
            romfile.id,
            &archive_type,
            compression,
            solid,
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert WUXs and WUAs
    for roms in wuxs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(connection).await?;
        let wud_romfile = disc_to_wud(
            progress_bar,
            source.clone(),
            &tmp_directory.path().join(&rom.name),
        )
        .await?;
        image_to_archive(
            connection,
            progress_bar,
            &source,
            &wud_romfile.romfile,
            tmp_directory.path(),
            game,
            roms,
            rom,
            romfile.id,
            &archive_type,
            compression,
            solid,
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert OREs
    for roms in ores.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let ore_romfile = romfile.as_common(connection).await?.as_ore()?;
        // as a PSV or VCI dump is, an ORE of one is no image to archive
        if ore_romfile.is_headered_card()? {
            continue;
        }
        let directory = ore_romfile.romfile.path.parent().unwrap();
        // the game's other OREs, a disk each, for a game of several
        let mut others: Vec<(i64, OreRomfile)> = Vec::new();
        let mut mixed = false;
        for other in roms {
            let id = other.romfile_id.unwrap();
            if id != romfile.id && !others.iter().any(|(known, _)| *known == id) {
                let other = romfiles_by_id.get(&id).unwrap();
                // a disk not converted yet, as a run that failed leaves it
                mixed |= !other.path.ends_with(ORE_EXTENSION);
                if !mixed {
                    others.push((id, other.as_common(connection).await?.as_ore()?));
                }
            }
        }
        if mixed || !others.is_empty() && !ore_romfile.is_rom()? {
            print_skip(
                progress_bar,
                &format!(
                    "\"{}\" is a game of several files, not all of them ROMs' OREs, skipping",
                    game.name
                ),
            );
            continue;
        }

        // a CD's cue sheet and tracks, a set's files, each ROM's file, each
        // disk's of a game of several an earlier version wrote an ORE a disk;
        // a disc image's ISO
        let files: Vec<(CommonRomfile, &Rom)> = if ore_romfile.is_cd()? {
            let cue_name = roms
                .iter()
                .find(|rom| rom.name.ends_with(CUE_EXTENSION))
                .map(|rom| rom.name.as_str());
            let cue_bin_romfile = ore_romfile
                .to_cue_bin_files(progress_bar, &tmp_directory.path(), cue_name)
                .await?;
            files_for_roms(cue_bin_romfile, roms)?
        } else if ore_romfile.is_set()? {
            let roms: Vec<&Rom> = roms.iter().collect();
            ore_romfile
                .to_files(progress_bar, tmp_directory.path(), &roms)
                .await?
                .into_iter()
                .zip(roms)
                .collect()
        } else if ore_romfile.is_rom()? {
            let mut files = Vec::new();
            for rom in roms {
                let ore = match others.iter().find(|(id, _)| rom.romfile_id == Some(*id)) {
                    Some((_, other)) => other,
                    None => &ore_romfile,
                };
                files.push((
                    ore.to_rom(progress_bar, &tmp_directory.path(), &rom.name)
                        .await?,
                    rom,
                ));
            }
            files
        } else {
            let iso_romfile = ore_romfile
                .to_iso(progress_bar, &tmp_directory.path())
                .await?;
            vec![(iso_romfile.romfile, rom)]
        };

        let mut archive_romfiles: Vec<ArchiveRomfile> = vec![];
        for (file, _) in &files {
            archive_romfiles.push(
                file.to_archive(
                    progress_bar,
                    &tmp_directory.path(),
                    &directory,
                    &game.name,
                    &archive_type,
                    compression,
                    solid,
                )
                .await?,
            );
        }

        if check {
            let mut error = false;
            for (archive_romfile, (_, rom)) in archive_romfiles.iter().zip(&files) {
                if archive_romfile
                    .check(connection, progress_bar, header, &[rom])
                    .await
                    .is_err()
                {
                    error = true;
                    break;
                }
            }
            if error {
                print_error(progress_bar, "Integrity check failed, reverting conversion");
                archive_romfiles
                    .first()
                    .unwrap()
                    .romfile
                    .delete(progress_bar, false)
                    .await?;
                continue;
            }
        }

        let archive_romfile = &archive_romfiles.first().unwrap().romfile;
        if diff {
            let mut sources = vec![&ore_romfile.romfile];
            sources.extend(others.iter().map(|(_, other)| &other.romfile));
            print_diff(
                connection,
                progress_bar,
                &roms.iter().collect::<Vec<&Rom>>(),
                &sources,
                &[archive_romfile],
            )
            .await?;
        }

        let mut transaction = begin_immediate_transaction(connection).await;
        archive_romfile
            .update(&mut transaction, progress_bar, romfile.id)
            .await?;
        // every disk's ROM in the one archive, the other OREs' romfiles gone
        let mut leftovers = Leftovers::of(&[&ore_romfile.romfile]);
        for (id, other) in &others {
            for rom in roms.iter().filter(|rom| rom.romfile_id == Some(*id)) {
                update_rom_romfile(&mut transaction, rom.id, Some(romfile.id)).await;
            }
            delete_romfile_by_id(&mut transaction, *id).await;
            leftovers.files.push(other.romfile.clone());
        }

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert RVZs
    for roms in rvzs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = rvz_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
        image_to_archive(
            connection,
            progress_bar,
            &decoded.source,
            &decoded.inner.romfile,
            tmp_directory.path(),
            game,
            roms,
            rom,
            romfile.id,
            &archive_type,
            compression,
            solid,
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert ZSOs
    for roms in zsos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = xso_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
        image_to_archive(
            connection,
            progress_bar,
            &decoded.source,
            &decoded.inner.romfile,
            tmp_directory.path(),
            game,
            roms,
            rom,
            romfile.id,
            &archive_type,
            compression,
            solid,
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert archives
    for roms in archives.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let romfile = romfiles_by_id
            .get(&roms.first().unwrap().romfile_id.unwrap())
            .unwrap();
        let source = romfile.as_common(connection).await?;
        let archive_romfiles = source.as_archive(progress_bar, None).await?;
        let source_archive_type = archive::type_of(&source.path)?;
        // without entries, it is left to the lookup, which warns
        if source_archive_type == archive_type && !recompress && !archive_romfiles.is_empty() {
            continue;
        }
        let all_roms: Vec<&Rom> = roms.iter().collect();
        let Some(archived_roms) = find_archived_roms(
            connection,
            progress_bar,
            &source.path,
            &archive_romfiles,
            &all_roms,
            game,
        )
        .await
        else {
            continue;
        };
        let mut archive_romfiles_roms: Vec<(ArchiveRomfile, &Rom)> = vec![];
        for (archive_romfile, rom) in archived_roms.into_iter().zip(roms) {
            if source_archive_type != archive_type {
                archive_romfiles_roms.push((
                    archive_romfile
                        .to_archive(
                            progress_bar,
                            &tmp_directory.path(),
                            &archive_romfile.romfile.path.parent().unwrap(),
                            &game.name,
                            &archive_type,
                            compression,
                            solid,
                        )
                        .await?,
                    rom,
                ));
            } else {
                archive_romfiles_roms.push((
                    archive_romfile
                        .to_archive(
                            progress_bar,
                            &tmp_directory.path(),
                            &tmp_directory.path(),
                            &game.name,
                            &archive_type,
                            compression,
                            solid,
                        )
                        .await?,
                    rom,
                ));
            }
        }

        if let Some(archive_romfile_rom) = archive_romfiles_roms.first() {
            if check {
                let mut error = false;
                for (archive_romfile, rom) in &archive_romfiles_roms {
                    if archive_romfile
                        .check(connection, progress_bar, header, &[rom])
                        .await
                        .is_err()
                    {
                        error = true;
                        break;
                    };
                }
                if error {
                    print_error(progress_bar, "Integrity check failed, reverting conversion");
                    if source_archive_type != archive_type {
                        archive_romfile_rom
                            .0
                            .romfile
                            .delete(progress_bar, false)
                            .await?;
                    }
                    continue;
                }
            }

            let archive_romfile = &archive_romfile_rom.0.romfile;
            let (archive_romfile, leftovers) = if source_archive_type != archive_type {
                (archive_romfile.clone(), Leftovers::of(&[&source]))
            } else {
                // the rename replaces the source in one step
                (
                    archive_romfile
                        .rename(progress_bar, &source.path, false)
                        .await?,
                    Leftovers::default(),
                )
            };
            let mut transaction = begin_immediate_transaction(connection).await;
            archive_romfile
                .update(&mut transaction, progress_bar, romfile.id)
                .await?;
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert others
    for (game_id, mut roms) in roms_by_game_id {
        if roms.len() == 1 && !system.arcade {
            let rom = roms.first().unwrap();
            let game = games_by_id.get(&rom.game_id).unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let common_romfile = romfile.as_common(connection).await?;
            let archive_romfile = common_romfile
                .to_archive(
                    progress_bar,
                    &common_romfile.path.parent().unwrap(),
                    &common_romfile.path.parent().unwrap(),
                    &game.name,
                    &archive_type,
                    compression,
                    solid,
                )
                .await?;

            finish_conversion(
                connection,
                progress_bar,
                &archive_romfile,
                romfile.id,
                None,
                &common_romfile,
                check.then_some((header, &[rom])),
                diff.then_some(&[rom]),
                false,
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
            let first_romfile = first_outside_trash(&roms, &romfiles_by_id);
            let directory = first_romfile
                .as_common(connection)
                .await?
                .path
                .parent()
                .unwrap()
                .to_path_buf();

            // an arcade game's or a NUS title's folder becomes its archive
            let nus_title = roms.iter().any(|rom| is_tmd_name(&rom.name));
            let in_folder = system.arcade || nus_title;

            let romfiles = roms
                .iter()
                .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
                .collect::<Vec<&Romfile>>();
            let is_partly_in_trash =
                !is_in_trash(first_romfile) && romfiles.iter().copied().any(is_in_trash);
            // a damaged file, as check-roms moves to Trash, would fail the check
            // below, and the archive left with the other files would be in the
            // way once that one is replaced
            if check && is_partly_in_trash {
                let mut error = false;
                for (romfile, rom) in romfiles.iter().zip(&roms) {
                    let common_romfile = romfile.as_common(connection).await?;
                    if common_romfile
                        .check(connection, progress_bar, header, &[rom])
                        .await
                        .is_err()
                    {
                        error = true;
                        break;
                    }
                }
                if error {
                    print_error(progress_bar, "Integrity check failed, skipping conversion");
                    continue;
                }
            }
            // adding a file to a ZIP that has one of its name fails, and ends the run
            let zip_path = directory.with_file_name(format!("{}.{ZIP_EXTENSION}", game.name));
            if system.arcade
                && zip_path.is_file()
                && archive::parse_archive_entries(&zip_path)
                    .await?
                    .iter()
                    .any(|(name, ..)| roms.iter().any(|rom| rom.name == *name))
            {
                print_warning(
                    progress_bar,
                    &format!(
                        "\"{}\" already has a file named as one of \"{}\", skipping. If it holds other games' ROMs, \"rebuild-roms -f -m MERGED\" puts the set back together",
                        zip_path.display(),
                        game.name
                    ),
                );
                continue;
            }
            let mut archive_romfiles: Vec<ArchiveRomfile> = vec![];
            for romfile in &romfiles {
                let common_romfile = romfile.as_common(connection).await?;
                let archive_romfile = common_romfile
                    .to_archive(
                        progress_bar,
                        &common_romfile.path.parent().unwrap(),
                        &match in_folder {
                            true => directory.parent().unwrap(),
                            false => directory.as_path(),
                        },
                        &game.name,
                        &archive_type,
                        compression,
                        solid,
                    )
                    .await?;
                archive_romfiles.push(archive_romfile);
            }

            if check {
                let mut results: Vec<Result<()>> = vec![];
                for (archive_romfile, rom) in archive_romfiles.iter().zip(&roms) {
                    let result = archive_romfile
                        .check(connection, progress_bar, header, &[rom])
                        .await;
                    if result.is_err() {
                        print_error(progress_bar, "Integrity check failed, reverting conversion");
                        archive_romfile.delete_file(progress_bar).await?;
                    }
                    results.push(result);
                }
                if results.par_iter().any(|result| result.is_err()) {
                    continue;
                }
            }

            let archive_romfile = &archive_romfiles.first().unwrap().romfile;
            if diff {
                let mut common_romfiles: Vec<CommonRomfile> = vec![];
                for romfile in &romfiles {
                    common_romfiles.push(romfile.as_common(connection).await?)
                }
                print_diff(
                    connection,
                    progress_bar,
                    &roms.iter().collect::<Vec<&Rom>>(),
                    &common_romfiles.iter().collect::<Vec<&CommonRomfile>>(),
                    &[archive_romfile],
                )
                .await?;
            }

            let mut transaction = begin_immediate_transaction(connection).await;
            let archive_romfile_id = match find_romfile_by_file(
                &mut transaction,
                Some(system.id),
                &archive_romfile.path,
            )
            .await?
            {
                Some(romfile) => {
                    archive_romfile
                        .clone()
                        .with_system(Some(system.id))
                        .update(&mut transaction, progress_bar, romfile.id)
                        .await?;
                    // a clone stub left at this path now holds real ROMs, and
                    // must not be deleted as an unwanted stub
                    if romfile.romfile_type != RomfileType::Romfile as i64 {
                        update_romfile_type(&mut transaction, romfile.id, RomfileType::Romfile)
                            .await;
                    }
                    romfile.id
                }
                None => {
                    archive_romfile
                        .create(
                            &mut transaction,
                            progress_bar,
                            RomfileType::Romfile,
                            Some(system.id),
                        )
                        .await?
                }
            };

            for rom in &roms {
                delete_romfile_by_id(&mut transaction, rom.romfile_id.unwrap()).await;
                update_rom_romfile(&mut transaction, rom.id, Some(archive_romfile_id)).await;
            }
            let mut files = vec![];
            for rom in roms {
                files.push(
                    romfiles_by_id
                        .get(&rom.romfile_id.unwrap())
                        .unwrap()
                        .as_common(&mut transaction)
                        .await?,
                );
            }
            Leftovers {
                files,
                // only once no file is left in it: it may be Trash or the system's
                // folder, and the CHD of an arcade game's disk stays in it
                folder: in_folder.then_some(directory),
            }
            .commit_then_delete(transaction, progress_bar)
            .await?;
        }
    }

    Ok(())
}

/// Archives `image`, decoded from `source` into `directory`, beside `source`,
/// then checks and persists it through `finish_conversion`.
#[allow(clippy::too_many_arguments)]
async fn image_to_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    source: &CommonRomfile,
    image: &CommonRomfile,
    directory: &Path,
    game: &Game,
    roms: &[Rom],
    rom: &Rom,
    romfile_id: i64,
    archive_type: &archive::ArchiveType,
    compression: &ArchiveCompression,
    solid: bool,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<()> {
    let archive_romfile = image
        .to_archive(
            progress_bar,
            &directory,
            &source.path.parent().unwrap(),
            &game.name,
            archive_type,
            compression,
            solid,
        )
        .await?;
    let diff_roms = roms.iter().collect::<Vec<&Rom>>();
    finish_conversion(
        connection,
        progress_bar,
        &archive_romfile,
        romfile_id,
        None,
        source,
        check.then_some((header, &[rom])),
        diff.then_some(diff_roms.as_slice()),
        false,
    )
    .await
}

/// What the paths to one file have in common, however each is written: a CUE sheet
/// can write a name in another case where the file system ignores it, which
/// `canonicalize` keeps on Linux.
#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn file_identity(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// Warns that a game is skipped, as its conversion to `format` would delete a file
/// that the new one does not hold.
async fn warn_lost_file(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game_id: i64,
    lost_file: &str,
    format: &str,
) {
    let game = find_game_by_id(connection, game_id).await;
    print_warning(
        progress_bar,
        &format!(
            "\"{}\" would lose \"{}\" in a conversion to {}, skipping",
            game.name, lost_file, format
        ),
    );
}

/// Skips a game with a BIN that the CUE sheet of `cue_bin_romfile` does not name,
/// such as a second disc's: the new file would not hold it, and the conversion
/// deletes every BIN.
async fn skip_unnamed_bin(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game_id: i64,
    cue_bin_romfile: &CueBinRomfile,
    format: &str,
) -> Result<bool> {
    let cue_path = &cue_bin_romfile.cue_romfile.path;
    let cue = tokio::fs::read(cue_path).await?;
    let named_files: Vec<_> = get_cue_file_names(&cue)
        .into_iter()
        .map(|name| file_identity(&cue_path.with_file_name(name)))
        .collect();
    let unnamed_bin = cue_bin_romfile
        .bin_romfiles
        .iter()
        .find(|romfile| !named_files.contains(&file_identity(&romfile.path)));
    let Some(romfile) = unnamed_bin else {
        return Ok(false);
    };
    let name = romfile.path.file_name().unwrap().to_string_lossy();
    warn_lost_file(connection, progress_bar, game_id, &name, format).await;
    Ok(true)
}

/// Whether the game `roms` belong to is a GDI set, warning that it is skipped.
/// Its DAT tells: an import converts incomplete games too, whose sheet may not
/// be among `roms`.
async fn skip_gdi_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[Rom],
    format: &str,
) -> bool {
    let game_id = roms.first().unwrap().game_id;
    let is_gdi_game = find_roms_by_game_id_no_parents(connection, game_id)
        .await
        .iter()
        .any(|rom| has_extension(Path::new(&rom.name), GDI_EXTENSION));
    if is_gdi_game {
        let game = find_game_by_id(connection, game_id).await;
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" is a GDI set, not converted to {}, skipping",
                game.name, format
            ),
        );
    }
    is_gdi_game
}

/// Whether the DAT of the GDI set `roms` lists a CUE sheet too, warning that the set
/// is skipped: the way back from a CHD would go by that sheet, which cuts the disc
/// elsewhere.
async fn skip_gdi_game_with_cue(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[Rom],
    format: &str,
) -> bool {
    let game_id = roms.first().unwrap().game_id;
    let dat_roms = find_roms_by_game_id_no_parents(connection, game_id).await;
    let lists = |extension| {
        dat_roms
            .iter()
            .any(|rom| has_extension(Path::new(&rom.name), extension))
    };
    let has_both_sheets = lists(GDI_EXTENSION) && lists(CUE_EXTENSION);
    if has_both_sheets {
        let game = find_game_by_id(connection, game_id).await;
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" has a CUE sheet beside its GDI one, not converted to {}, skipping",
                game.name, format
            ),
        );
    }
    has_both_sheets
}

fn is_in_trash(romfile: &Romfile) -> bool {
    Path::new(&romfile.path)
        .components()
        .any(|component| component.as_os_str() == "Trash")
}

/// The first file of `roms`, a game's, outside `Trash`, beside which the one file
/// made of them all goes: in `Trash`, a purge would delete the game's good files
/// with it. The first file when all of them are in `Trash`.
fn first_outside_trash<'a>(roms: &[Rom], romfiles_by_id: &'a HashMap<i64, Romfile>) -> &'a Romfile {
    let mut romfiles = roms
        .iter()
        .map(|rom| &romfiles_by_id[&rom.romfile_id.unwrap()]);
    let first = romfiles.clone().next().unwrap();
    romfiles
        .find(|romfile| !is_in_trash(romfile))
        .unwrap_or(first)
}

#[allow(clippy::too_many_arguments)]
async fn to_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    games_by_id: HashMap<i64, Game>,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    recompress: bool,
    diff: bool,
    check: bool,
    header: &Option<Header>,
    cd_compression_algorithms: &[String],
    cd_hunk_size: &Option<usize>,
    dvd_compression_algorithms: &[String],
    dvd_hunk_size: &Option<usize>,
    hd_compression_algorithms: &[String],
    hd_hunk_size: &Option<usize>,
    ld_compression_algorithms: &[String],
    ld_hunk_size: &Option<usize>,
    parents: bool,
    prompt_for_parents: bool,
) -> Result<()> {
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition loose GDIs, before CUE/BINs and ISOs as they can have such files; the
    // sheet of a set in a CHD is loose too
    let (gdis, others): (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) =
        others.into_iter().partition(|(_, roms)| {
            let has_file = |extension| {
                roms.iter().any(|rom| {
                    let romfile = &romfiles_by_id[&rom.romfile_id.unwrap()];
                    has_extension(Path::new(&romfile.path), extension)
                })
            };
            has_file(GDI_EXTENSION) && !has_file(CHD_EXTENSION)
        });

    // partition CUE/BINs
    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition CSOs
    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition ZSOs
    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    // partition CHDs
    let (mut chds, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);
    // make sure children are converted before parents
    let lineage = ChdLineage::load(connection, &chds, &romfiles_by_id).await?;
    lineage.sort(&mut chds);

    let gdi_options = GdiChdOptions {
        header,
        compression_algorithms: cd_compression_algorithms,
        hunk_size: cd_hunk_size,
        parents,
        prompt_for_parents,
        check,
        diff,
    };

    // convert archives
    let mut shared_archive_ids: HashSet<i64> = HashSet::new();
    for roms in archives.values() {
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        // the DAT tells, as the sheet may be missing
        if find_gdi_rom(connection, game.id).await.is_some() {
            gdi_archive_to_chd(
                connection,
                progress_bar,
                game,
                roms,
                &romfiles_by_id,
                &mut shared_archive_ids,
                &gdi_options,
            )
            .await?;
            continue;
        }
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
        let parent_chd_romfile =
            find_parent_chd(connection, game, parents, prompt_for_parents).await?;

        if roms.len() == 1 {
            let rom = roms.first().unwrap();
            let Some(archive_romfile) =
                find_archived_rom(connection, progress_bar, rom, romfile).await?
            else {
                continue;
            };
            let common_romfile = archive_romfile
                .to_common(progress_bar, &tmp_directory.path())
                .await?;
            let mut extension = common_romfile
                .path
                .extension()
                .unwrap()
                .to_str()
                .unwrap()
                .to_lowercase();
            if extension != ISO_EXTENSION
                && let Some(mimetype) = get_mimetype(&common_romfile.path).await?
            {
                extension = mimetype.extension().to_string();
            }
            let chd_romfile = match extension.as_str() {
                ISO_EXTENSION => {
                    common_romfile
                        .as_iso()?
                        .to_chd(
                            progress_bar,
                            &archive_romfile.romfile.path.parent().unwrap(),
                            cd_compression_algorithms,
                            cd_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                RDSK_EXTENSION => {
                    common_romfile
                        .as_rdsk()
                        .await?
                        .to_chd(
                            progress_bar,
                            &archive_romfile.romfile.path.parent().unwrap(),
                            hd_compression_algorithms,
                            hd_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                RIFF_EXTENSION => {
                    common_romfile
                        .as_riff()
                        .await?
                        .to_chd(
                            progress_bar,
                            &archive_romfile.romfile.path.parent().unwrap(),
                            ld_compression_algorithms,
                            ld_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                _ => {
                    print_skip(progress_bar, "Unsupported file type, skipping");
                    continue;
                }
            };
            let source = romfile.as_common(connection).await?;
            finish_conversion(
                connection,
                progress_bar,
                &chd_romfile,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
                &source,
                check.then_some((header, &[rom])),
                diff.then_some(&[rom]),
                false,
            )
            .await?;
        } else {
            let (mut cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
                .iter()
                .partition(|rom| rom.name.ends_with(CUE_EXTENSION));

            if cue_roms.is_empty() {
                print_skip(progress_bar, "No CUE file, skipping");
                continue;
            }

            let cue_rom = cue_roms.pop().unwrap();
            // the archive goes, and one sheet alone is taken out of it
            if let Some(rom) = cue_roms.first() {
                warn_lost_file(connection, progress_bar, game.id, &rom.name, "CHD").await;
                continue;
            }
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
            let cue_bin_romfile = decoded.inner;
            if skip_unnamed_bin(connection, progress_bar, game.id, &cue_bin_romfile, "CHD").await? {
                continue;
            }
            let chd_romfile = cue_bin_romfile
                .to_chd(
                    progress_bar,
                    &decoded.source.path.parent().unwrap(),
                    cd_compression_algorithms,
                    cd_hunk_size,
                    parent_as_common(connection, &parent_chd_romfile).await?,
                )
                .await?;
            if check
                && chd_romfile
                    .check(connection, progress_bar, header, &bin_roms)
                    .await
                    .is_err()
            {
                print_error(progress_bar, "Integrity check failed, reverting conversion");
                chd_romfile.romfile.delete(progress_bar, false).await?;
                continue;
            };
            if diff {
                print_diff(
                    connection,
                    progress_bar,
                    &roms.iter().collect::<Vec<&Rom>>(),
                    &[&decoded.source],
                    &[&cue_bin_romfile.cue_romfile, &chd_romfile.romfile],
                )
                .await?;
            }
            let cue_romfile = cue_bin_romfile
                .cue_romfile
                .rename(
                    progress_bar,
                    &decoded
                        .source
                        .path
                        .parent()
                        .unwrap()
                        .join(cue_bin_romfile.cue_romfile.path.file_name().unwrap()),
                    false,
                )
                .await?;
            let mut transaction = begin_immediate_transaction(connection).await;
            let cue_romfile_id = cue_romfile
                .create(
                    &mut transaction,
                    progress_bar,
                    RomfileType::Romfile,
                    Some(game.system_id),
                )
                .await?;
            update_rom_romfile(&mut transaction, cue_rom.id, Some(cue_romfile_id)).await;
            chd_romfile
                .romfile
                .update(&mut transaction, progress_bar, romfile.id)
                .await?;
            update_romfile_parent(
                &mut transaction,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            )
            .await;
            Leftovers::of(&[&decoded.source])
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert CUE/BIN
    for roms in cue_bins.values() {
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(connection, game, parents, prompt_for_parents).await?;
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let cue_bin_romfile = assemble_cue_bin(
            connection,
            &romfiles_by_id,
            cue_roms.first().unwrap(),
            &bin_roms,
        )
        .await?;
        if skip_unnamed_bin(connection, progress_bar, game.id, &cue_bin_romfile, "CHD").await? {
            continue;
        }
        let chd_romfile = cue_bin_romfile
            .to_chd(
                progress_bar,
                &cue_bin_romfile.cue_romfile.path.parent().unwrap(),
                cd_compression_algorithms,
                cd_hunk_size,
                parent_as_common(connection, &parent_chd_romfile).await?,
            )
            .await?;

        if check
            && chd_romfile
                .check(connection, progress_bar, header, &bin_roms)
                .await
                .is_err()
        {
            print_error(progress_bar, "Integrity check failed, reverting conversion");
            chd_romfile.romfile.delete(progress_bar, false).await?;
            continue;
        };

        if diff {
            let roms = [cue_roms.as_slice(), bin_roms.as_slice()].concat();
            let romfiles = [
                &[cue_bin_romfile.cue_romfile],
                cue_bin_romfile.bin_romfiles.as_slice(),
            ]
            .concat();
            print_diff(
                connection,
                progress_bar,
                &roms,
                &romfiles.iter().collect::<Vec<&CommonRomfile>>(),
                &[&chd_romfile.romfile],
            )
            .await?;
        }

        let mut transaction = begin_immediate_transaction(connection).await;
        let chd_romfile_id = chd_romfile
            .romfile
            .create(
                &mut transaction,
                progress_bar,
                RomfileType::Romfile,
                Some(game.system_id),
            )
            .await?;
        update_romfile_parent(
            &mut transaction,
            chd_romfile_id,
            parent_chd_romfile.as_ref().map(|romfile| romfile.id),
        )
        .await;
        let mut leftovers = Leftovers::default();
        for bin_rom in bin_roms {
            let bin_romfile = romfiles_by_id.get(&bin_rom.romfile_id.unwrap()).unwrap();
            update_rom_romfile(&mut transaction, bin_rom.id, Some(chd_romfile_id)).await;
            delete_romfile_by_id(&mut transaction, bin_romfile.id).await;
            leftovers
                .files
                .push(bin_romfile.as_common(&mut transaction).await?);
        }

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert GDIs
    for roms in gdis.values() {
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        if skip_gdi_game_with_cue(connection, progress_bar, roms, "CHD").await {
            continue;
        }
        let roms: Vec<&Rom> = roms.iter().collect();
        let files = romfiles_as_common(connection, &romfiles_by_id, &roms).await?;
        let Some(set) = or_skip_game(
            progress_bar,
            assemble_gdi(connection, progress_bar, header, files).await,
        ) else {
            continue;
        };
        gdi_to_chd(
            connection,
            progress_bar,
            game,
            set,
            None,
            &romfiles_by_id,
            &gdi_options,
        )
        .await?;
    }

    // convert ISOs
    for roms in isos.values() {
        if skip_gdi_game(connection, progress_bar, roms, "CHD").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(connection, game, parents, prompt_for_parents).await?;
        let decoded = common_as_source(connection, romfile).await?;
        let chd_romfile = decoded
            .inner
            .as_iso()?
            .to_chd(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                dvd_compression_algorithms,
                dvd_hunk_size,
                parent_as_common(connection, &parent_chd_romfile).await?,
            )
            .await?;
        finish_conversion(
            connection,
            progress_bar,
            &chd_romfile,
            romfile.id,
            parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            &decoded.source,
            check.then_some((header, &[rom])),
            diff.then_some(&[rom]),
            false,
        )
        .await?;
    }

    // convert CSOs/ZSOs
    for roms in csos.values().chain(zsos.values()) {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(connection, game, parents, prompt_for_parents).await?;
        let decoded = xso_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
        let chd_romfile = decoded
            .inner
            .to_chd(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                dvd_compression_algorithms,
                dvd_hunk_size,
                parent_as_common(connection, &parent_chd_romfile).await?,
            )
            .await?;
        finish_conversion(
            connection,
            progress_bar,
            &chd_romfile,
            romfile.id,
            parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            &decoded.source,
            check.then_some((header, &[rom])),
            diff.then_some(&[rom]),
            false,
        )
        .await?;
    }

    // convert RDSKs/RIFFs
    for roms in others.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(connection, game, parents, prompt_for_parents).await?;
        let mimetype = get_mimetype(&romfile.as_common(connection).await?.path).await?;
        if let Some(mimetype) = mimetype {
            let chd_romfile = match mimetype.extension() {
                RDSK_EXTENSION => {
                    let rdsk_romfile = romfile.as_common(connection).await?.as_rdsk().await?;
                    rdsk_romfile
                        .to_chd(
                            progress_bar,
                            &rdsk_romfile.romfile.path.parent().unwrap(),
                            hd_compression_algorithms,
                            hd_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                RIFF_EXTENSION => {
                    let riff_romfile = romfile.as_common(connection).await?.as_riff().await?;
                    riff_romfile
                        .to_chd(
                            progress_bar,
                            &riff_romfile.romfile.path.parent().unwrap(),
                            ld_compression_algorithms,
                            ld_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                _ => {
                    print_skip(progress_bar, "Unsupported file type, skipping");
                    continue;
                }
            };
            let source = romfile.as_common(connection).await?;
            finish_conversion(
                connection,
                progress_bar,
                &chd_romfile,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
                &source,
                check.then_some((header, &[rom])),
                diff.then_some(&[rom]),
                false,
            )
            .await?;
        }
    }
    // convert CHDs
    if recompress {
        for roms in chds.values() {
            // rebuilt from its CUE/BIN, a GDI set's CHD could lose its GDI layout
            if skip_gdi_game(connection, progress_bar, roms, "another CHD").await {
                continue;
            }
            let Some(ChdGameRoms {
                chd_romfile: romfile,
                chd_roms: bin_roms,
                ..
            }) = or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
            else {
                continue;
            };
            let tmp_directory = create_tmp_directory(connection).await?;
            let game = games_by_id.get(&bin_roms.first().unwrap().game_id).unwrap();
            let parent_chd_romfile =
                find_parent_chd(connection, game, parents, prompt_for_parents).await?;
            if !find_romfiles_by_parent_id(connection, romfile.id)
                .await
                .is_empty()
                || lineage.has_children(romfile.id)
            {
                print_skip(progress_bar, "CHD has children, skipping");
                continue;
            }

            let chd_romfile = romfile_as_chd(connection, romfile).await?;

            let new_chd_romfile = match chd_romfile.chd_type {
                ChdType::Cd => {
                    chd_romfile
                        .to_cue_bin(progress_bar, &tmp_directory.path(), None, &[], false)
                        .await?
                        .to_chd(
                            progress_bar,
                            &tmp_directory.path(),
                            cd_compression_algorithms,
                            cd_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                ChdType::Dvd => {
                    chd_romfile
                        .to_iso(progress_bar, &tmp_directory.path())
                        .await?
                        .to_chd(
                            progress_bar,
                            &tmp_directory.path(),
                            dvd_compression_algorithms,
                            dvd_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                ChdType::Hd => {
                    chd_romfile
                        .to_rdsk(progress_bar, &tmp_directory.path())
                        .await?
                        .to_chd(
                            progress_bar,
                            &tmp_directory.path(),
                            hd_compression_algorithms,
                            hd_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                ChdType::Ld => {
                    chd_romfile
                        .to_riff(progress_bar, &tmp_directory.path())
                        .await?
                        .to_chd(
                            progress_bar,
                            &tmp_directory.path(),
                            ld_compression_algorithms,
                            ld_hunk_size,
                            parent_as_common(connection, &parent_chd_romfile).await?,
                        )
                        .await?
                }
            };

            let diff_roms = roms.iter().collect::<Vec<&Rom>>();

            finish_conversion(
                connection,
                progress_bar,
                &new_chd_romfile,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
                &chd_romfile.romfile,
                check.then_some((header, bin_roms.as_slice())),
                diff.then_some(diff_roms.as_slice()),
                true,
            )
            .await?;
        }
    }

    Ok(())
}

/// How to make the CHD of a GDI set.
struct GdiChdOptions<'a> {
    header: &'a Option<Header>,
    compression_algorithms: &'a [String],
    hunk_size: &'a Option<usize>,
    parents: bool,
    prompt_for_parents: bool,
    check: bool,
    diff: bool,
}

/// Converts a GDI set in an archive to a CHD. Its other files go where `ORIGINAL`
/// would put them, and the CHD with them. The archive is kept as long as another
/// game has ROMs in it.
async fn gdi_archive_to_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game: &Game,
    roms: &[Rom],
    romfiles_by_id: &HashMap<i64, Romfile>,
    shared_archive_ids: &mut HashSet<i64>,
    options: &GdiChdOptions<'_>,
) -> Result<()> {
    if skip_gdi_game_with_cue(connection, progress_bar, roms, "CHD").await {
        return Ok(());
    }
    let romfile = &romfiles_by_id[&roms.first().unwrap().romfile_id.unwrap()];
    // a ROM of the DAT with no file yet may be in the archive all the same
    let missing_roms = find_roms_without_romfile_by_game_ids(connection, &[game.id]).await;
    if !missing_roms.is_empty() || roms.iter().any(|rom| rom.romfile_id != Some(romfile.id)) {
        print_warning(
            progress_bar,
            &format!("\"{}\" is not whole in one archive, skipping", game.name),
        );
        return Ok(());
    }
    let archive = romfile.as_common(connection).await?;
    let archive_romfiles = archive.as_archive(progress_bar, None).await;
    let Some(archive_romfiles) = or_skip_game(progress_bar, archive_romfiles) else {
        return Ok(());
    };
    let all_roms: Vec<&Rom> = roms.iter().collect();
    let Some(archived_roms) = find_archived_roms(
        connection,
        progress_bar,
        &archive.path,
        &archive_romfiles,
        &all_roms,
        game,
    )
    .await
    else {
        return Ok(());
    };

    let tmp_directory = create_tmp_directory(connection).await?;
    let extracted: Result<AssembledGdi<'_>> = async {
        let mut files = Vec::with_capacity(roms.len());
        for (archived_rom, rom) in archived_roms.into_iter().zip(roms) {
            let directory = tmp_directory.path();
            files.push((
                rom,
                extract_rom(connection, progress_bar, archived_rom, rom, directory).await?,
            ));
        }
        assemble_gdi(connection, progress_bar, options.header, files).await
    }
    .await
    .with_context(|| format!("Failed to extract the GDI set of \"{}\"", romfile.path));
    let Some(set) = or_skip_game(progress_bar, extracted) else {
        return Ok(());
    };

    let mut directory = archive.path.parent().unwrap().to_path_buf();
    let entries = archive_romfiles.len();
    if is_shared_archive(connection, romfile, entries, roms.len(), shared_archive_ids).await {
        directory.push(&game.name);
    }
    gdi_to_chd(
        connection,
        progress_bar,
        game,
        set,
        Some((archive, directory)),
        romfiles_by_id,
        options,
    )
    .await
}

/// Puts the tracks of a GDI set in a CHD beside its sheet, which stays loose with the
/// set's other files. A set extracted from an `archive` goes to the directory after it.
async fn gdi_to_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game: &Game,
    set: AssembledGdi<'_>,
    archive: Option<(CommonRomfile, PathBuf)>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    options: &GdiChdOptions<'_>,
) -> Result<()> {
    let AssembledGdi {
        gdi,
        gdi_rom,
        track_roms,
        companions,
    } = set;
    let header = options.header;
    let directory = match &archive {
        Some((_, directory)) => directory,
        None => gdi.gdi_romfile.path.parent().unwrap(),
    };
    // loose already, or out of the archive with the CHD
    let new_files: Vec<(&Rom, &CommonRomfile)> = match &archive {
        Some(_) => std::iter::once((gdi_rom, &gdi.gdi_romfile))
            .chain(companions.iter().map(|(rom, file)| (*rom, file)))
            .collect(),
        None => vec![],
    };
    // named after the game: sheets of the same name are common
    let chd_path = directory.join(format!("{}.{CHD_EXTENSION}", game.name));
    let new_places = new_files.iter().map(|(rom, _)| directory.join(&rom.name));
    if std::iter::once(chd_path.clone())
        .chain(new_places)
        .any(|place| is_taken(progress_bar, &place) || is_folder_taken(progress_bar, &place))
    {
        return Ok(());
    }
    if options.check {
        for (rom, file) in &new_files {
            if !passes_check(connection, progress_bar, header, &[rom], *file).await? {
                return Ok(());
            }
        }
    }

    let parent_chd_romfile = find_parent_chd(
        connection,
        game,
        options.parents,
        options.prompt_for_parents,
    )
    .await?;
    let parent_romfile = parent_as_common(connection, &parent_chd_romfile).await?;
    let tmp_directory = create_tmp_directory(connection).await?;
    let Some(chd_romfile) = or_skip_game(
        progress_bar,
        gdi.to_chd(
            progress_bar,
            &tmp_directory.path(),
            options.compression_algorithms,
            options.hunk_size,
            parent_romfile,
        )
        .await,
    ) else {
        return Ok(());
    };
    if options.check
        && !passes_check(connection, progress_bar, header, &track_roms, &chd_romfile).await?
    {
        return Ok(());
    }
    if options.diff {
        let mut roms = vec![gdi_rom];
        roms.extend(&track_roms);
        let mut old_romfiles = vec![&gdi.gdi_romfile];
        old_romfiles.extend(&gdi.track_romfiles);
        let mut new_romfiles = vec![&chd_romfile.romfile, &gdi.gdi_romfile];
        if let Some((archive, _)) = &archive {
            old_romfiles = vec![archive];
            roms.extend(companions.iter().map(|(rom, _)| rom));
            new_romfiles.extend(companions.iter().map(|(_, file)| file));
        }
        print_diff(
            connection,
            progress_bar,
            &roms,
            &old_romfiles,
            &new_romfiles,
        )
        .await?;
    }

    let romfile = |rom: &Rom| &romfiles_by_id[&rom.romfile_id.unwrap()];
    let mut old_romfiles: Vec<(&str, &Romfile)> = vec![];
    old_romfiles.extend(
        parent_chd_romfile
            .as_ref()
            .map(|parent| ("Parent CHD", parent)),
    );
    if archive.is_some() {
        old_romfiles.push(("Archive", romfile(gdi_rom)));
    } else {
        old_romfiles.push(("GDI sheet", romfile(gdi_rom)));
        old_romfiles.extend(track_roms.iter().map(|rom| ("GDI track", romfile(rom))));
    }
    let mut files = vec![(&chd_romfile.romfile.path, chd_path)];
    let mut roms = vec![track_roms];
    for (rom, file) in new_files {
        files.push((&file.path, directory.join(&rom.name)));
        roms.push(vec![rom]);
    }
    let parent_id = parent_chd_romfile.as_ref().map(|parent| parent.id);
    let is_new_directory = !directory.exists();
    let stored = match stage_files(progress_bar, &files).await {
        Ok(staged_files) => {
            store_gdi_set(
                connection,
                progress_bar,
                game.system_id,
                staged_files,
                &roms,
                parent_id,
                &old_romfiles,
                romfiles_by_id,
            )
            .await
        }
        Err(error) => Err(error),
    };
    if is_new_directory {
        // made for a set that was not stored; one with files in it stays
        let _ = std::fs::remove_dir(directory);
    }
    stored
}

/// Puts the staged files made from a GDI set in their places, stores them, `roms`
/// being those each of them holds, and deletes the files these ROMs were in, but for
/// one that another game's ROMs are in too. The first file is a CHD when it has a
/// parent. The set is left alone when a place is taken, or when another connection,
/// since `romfiles`, those the new files were made from or go beside, were read, has
/// changed the row of one, converted a ROM or stored a child of a CHD, which cannot be
/// read without it.
#[allow(clippy::too_many_arguments)]
async fn store_gdi_set(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system_id: i64,
    staged_files: Vec<StagedFile>,
    roms: &[Vec<&Rom>],
    parent_id: Option<i64>,
    romfiles: &[(&str, &Romfile)],
    romfiles_by_id: &HashMap<i64, Romfile>,
) -> Result<()> {
    let mut old_romfiles: Vec<&Romfile> = roms
        .iter()
        .flatten()
        .map(|rom| &romfiles_by_id[&rom.romfile_id.unwrap()])
        .collect();
    old_romfiles.sort_by_key(|romfile| romfile.id);
    old_romfiles.dedup_by_key(|romfile| romfile.id);

    let mut transaction = try_begin_immediate_transaction(connection)
        .await
        .context("Failed to begin immediate transaction")?;
    for (name, romfile) in romfiles {
        if !is_row_unchanged(&mut transaction, romfile).await {
            print_skip(
                progress_bar,
                &format!("{name} converted or moved meanwhile, skipping"),
            );
            return Ok(());
        }
    }
    for romfile in &old_romfiles {
        // `sort-roms` moves a file before it stores its new path
        let path = romfile.as_common(&mut transaction).await?.path;
        if is_gone(progress_bar, &path) {
            return Ok(());
        }
        // a file that another game's ROMs are in too stays, its row unchanged, when
        // another run converts the set
        let held_roms = find_roms_by_romfile_id(&mut transaction, romfile.id).await;
        let is_held = |rom: &&Rom| {
            rom.romfile_id != Some(romfile.id) || held_roms.iter().any(|held| held.id == rom.id)
        };
        if !roms.iter().flatten().all(is_held) {
            print_skip(
                progress_bar,
                &format!("\"{}\" converted meanwhile, skipping", romfile.path),
            );
            return Ok(());
        }
        if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
            .await
            .is_empty()
        {
            print_skip(progress_bar, "CHD has children, skipping");
            return Ok(());
        }
    }

    let Some(placed_files) = place_files(progress_bar, staged_files)? else {
        return Ok(());
    };
    for (index, (path, roms)) in placed_files.iter().zip(roms).enumerate() {
        let romfile_id = CommonRomfile::from_path(path)?
            .create(
                &mut transaction,
                progress_bar,
                RomfileType::Romfile,
                Some(system_id),
            )
            .await?;
        if index == 0 {
            update_romfile_parent(&mut transaction, romfile_id, parent_id).await;
        }
        for rom in roms {
            update_rom_romfile(&mut transaction, rom.id, Some(romfile_id)).await;
        }
    }
    let mut leftovers = Leftovers::default();
    for romfile in old_romfiles {
        if find_roms_by_romfile_id(&mut transaction, romfile.id)
            .await
            .is_empty()
        {
            leftovers
                .files
                .push(romfile.as_common(&mut transaction).await?);
            delete_romfile_by_id(&mut transaction, romfile.id).await;
        } else {
            print_info(
                progress_bar,
                &format!(
                    "\"{}\" still holds ROMs that were not converted, keeping it",
                    romfile.path
                ),
            );
        }
    }
    commit_placed_files(transaction, placed_files).await?;
    leftovers.delete(progress_bar).await
}

/// Finds or prompts for the parent CHD romfile of a game, honoring the
/// parents/prompt flags.
async fn find_parent_chd(
    connection: &mut SqliteConnection,
    game: &Game,
    parents: bool,
    prompt_for_parents: bool,
) -> Result<Option<Romfile>> {
    if prompt_for_parents {
        prompt_for_parent_romfile(connection, game, CHD_EXTENSION).await
    } else if parents {
        Ok(find_parent_chd_romfile_by_game(connection, game).await)
    } else {
        Ok(None)
    }
}

async fn parent_as_common(
    connection: &mut SqliteConnection,
    parent_chd_romfile: &Option<Romfile>,
) -> Result<Option<CommonRomfile>> {
    Ok(match parent_chd_romfile {
        Some(romfile) => Some(romfile.as_common(connection).await?),
        None => None,
    })
}

/// The files a conversion replaced, deleted only once the transaction that
/// points the rows away from them is committed: deleted first, a failure
/// before the commit rolls the rows back onto files that are gone.
#[must_use]
#[derive(Default)]
struct Leftovers {
    files: Vec<CommonRomfile>,
    /// Removed after the files, if they leave no file in it or its subfolders.
    folder: Option<PathBuf>,
}

impl Leftovers {
    fn of(files: &[&CommonRomfile]) -> Self {
        Self {
            files: files.iter().map(|&file| file.clone()).collect(),
            ..Default::default()
        }
    }

    async fn commit_then_delete(
        self,
        transaction: Transaction<'_, Sqlite>,
        progress_bar: &ProgressBar,
    ) -> Result<()> {
        commit_transaction(transaction).await;
        self.delete(progress_bar).await
    }

    async fn delete(self, progress_bar: &ProgressBar) -> Result<()> {
        for file in self.files {
            file.delete(progress_bar, false).await?;
        }
        // the folder and its subfolders, deepest first, if there is nothing else in it
        if let Some(folder) = self.folder
            && let Ok(entries) = WalkDir::new(&folder)
                .contents_first(true)
                .into_iter()
                .collect::<Result<Vec<_>, _>>()
            && entries.iter().all(|entry| entry.file_type().is_dir())
        {
            print_action(progress_bar, &format!("Deleting \"{}\"", folder.display()));
            for entry in entries {
                match std::fs::remove_dir(entry.path()) {
                    Ok(()) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    // remove_dir cannot recurse: a file another process put there
                    // meanwhile stays
                    Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => break,
                    Err(error) => {
                        return Err(error).with_context(|| {
                            format!("Failed to delete \"{}\"", entry.path().display())
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

/// A finished file under a private name beside its place in the library, which
/// follows. It is deleted when dropped.
type StagedFile = (TempPath, PathBuf);

/// Moves finished `files` beside their places, which follow them. This can be a slow
/// copy, from another file system, so it is done before taking the write lock.
async fn stage_files(
    progress_bar: &ProgressBar,
    files: &[(&PathBuf, PathBuf)],
) -> Result<Vec<StagedFile>> {
    let mut staged_files = Vec::with_capacity(files.len());
    for (path, place) in files {
        print_action(progress_bar, &format!("Moving to \"{}\"", place.display()));
        let staged_path = create_part_file(place.parent().unwrap())?.into_temp_path();
        rename_file(progress_bar, path, &staged_path, true).await?;
        staged_files.push((staged_path, place.clone()));
    }
    Ok(staged_files)
}

/// Renames staged files to their places, all of them, or none when a place is taken.
/// The caller holds the write lock until their rows are stored, so that no other run
/// takes a place between the look and the renaming, nor has one of these files for
/// its own. They too are deleted when dropped, until [`commit_placed_files`].
fn place_files(
    progress_bar: &ProgressBar,
    staged_files: Vec<StagedFile>,
) -> Result<Option<Vec<TempPath>>> {
    let mut placed_files = Vec::with_capacity(staged_files.len());
    for (staged_path, place) in staged_files {
        if is_taken(progress_bar, &place) {
            return Ok(None);
        }
        staged_path
            .persist(&place)
            .map_err(|error| error.error)
            .with_context(|| format!("Failed to move a file to \"{}\"", place.display()))?;
        placed_files.push(TempPath::try_from_path(place)?);
    }
    Ok(Some(placed_files))
}

/// Commits the transaction that stores the rows of `placed_files`, and keeps them,
/// unless it fails.
async fn commit_placed_files(
    transaction: Transaction<'_, Sqlite>,
    mut placed_files: Vec<TempPath>,
) -> Result<()> {
    // kept before the outcome is known: a job cancelled here may have stored the rows
    for file in &mut placed_files {
        file.disable_cleanup(true);
    }
    let committed = transaction.commit().await;
    for file in &mut placed_files {
        file.disable_cleanup(committed.is_ok());
    }
    committed.context("Failed to commit transaction")
}

/// Whether `path` holds a file already, another ROM's or one the database does
/// not know, which writing there would replace, or a link, even to nothing.
fn is_taken(progress_bar: &ProgressBar, path: &Path) -> bool {
    let taken = path.exists() || path.is_symlink();
    if taken {
        warn_taken(progress_bar, path);
    }
    taken
}

/// Whether a file, or a link to nothing, stands where a folder of `path` would go.
fn is_folder_taken(progress_bar: &ProgressBar, path: &Path) -> bool {
    let mut folders = path.ancestors().skip(1);
    let existing = folders.find(|folder| folder.exists() || folder.is_symlink());
    existing.is_some_and(|folder| !folder.is_dir() && is_taken(progress_bar, folder))
}

fn warn_taken(progress_bar: &ProgressBar, path: &Path) {
    print_warning(
        progress_bar,
        &format!(
            "Target file \"{}\" already exists, skipping",
            path.display()
        ),
    );
}

fn is_not_found(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    })
}

/// Whether `path`, an archive to convert, is gone, which another run may have
/// converted or moved since this one read its row.
fn is_gone(progress_bar: &ProgressBar, path: &Path) -> bool {
    // one that can't be looked at is an error to report, not another run's doing
    let gone = matches!(path.try_exists(), Ok(false));
    if gone {
        print_warning(
            progress_bar,
            &format!("\"{}\" is no longer there, skipping", path.display()),
        );
    }
    gone
}

/// Whether `romfile`, a file's row as read before a conversion made its files, is
/// still that file's: another run that converted the game or moved the file deleted
/// it or pointed it at another one.
async fn is_row_unchanged(connection: &mut SqliteConnection, romfile: &Romfile) -> bool {
    find_romfiles_by_path(connection, &romfile.path)
        .await
        .iter()
        .any(|row| row.id == romfile.id)
}

/// Deletes the new `files`, extracted from the CHD of `romfile`, when `stored`,
/// the storing of their rows, failed: left behind, they would be in the way of
/// the next run, which would skip the game. They are kept when the CHD's row
/// changed, as they may be those of another run that converted the game. A
/// failed deletion is only warned about, for `stored` to be returned.
async fn or_delete(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    files: &[CommonRomfile],
    romfile: &Romfile,
    stored: Result<()>,
) -> Result<()> {
    if stored.is_err() && is_row_unchanged(connection, romfile).await {
        delete_or_warn(progress_bar, files).await;
    }
    stored
}

/// Deletes the files created at `paths` for a game in an archive that was not
/// converted: left behind, they would be in the way of the next run, which would
/// skip the game. One that the library uses is kept: `import-roms` puts a file in
/// the place of one with the same bytes. A failure, as when another run deletes a
/// file first, is only warned about, for the others to be deleted and the run to
/// go on.
async fn delete_unstored(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    paths: &[PathBuf],
) {
    for path in paths.iter().filter(|path| path.is_file()) {
        let deleted: Result<()> = async {
            let file = CommonRomfile::from_path(path)?;
            if !is_used_file(connection, progress_bar, &file, None).await? {
                file.delete(progress_bar, false).await?;
            }
            Ok(())
        }
        .await;
        if let Err(error) = deleted {
            print_warning(progress_bar, &format!("{error:#}"));
        }
    }
}

async fn delete_or_warn(progress_bar: &ProgressBar, files: &[CommonRomfile]) {
    for file in files {
        if let Err(error) = file.delete(progress_bar, false).await {
            print_warning(progress_bar, &format!("{error:#}"));
        }
    }
}

/// Begins the transaction that stores the rows of the new `files`, extracted
/// from the CHD or archive of `romfile`. No transaction is returned, and that file
/// stays, when another connection, while they were extracted and checked, changed
/// its row or stored a child of the CHD, which cannot be read without it, or when
/// another run that extracted the same files deleted them. The files are deleted
/// for a child, and kept for a changed row, as in [`or_delete`].
async fn begin_storing<'a>(
    connection: &'a mut SqliteConnection,
    progress_bar: &ProgressBar,
    files: &[CommonRomfile],
    romfile: &Romfile,
) -> Result<Option<Transaction<'a, Sqlite>>> {
    let mut transaction = try_begin_immediate_transaction(connection)
        .await
        .context("Failed to begin immediate transaction")?;
    if !is_row_unchanged(&mut transaction, romfile).await {
        print_skip(progress_bar, "File converted or moved meanwhile, skipping");
        return Ok(None);
    }
    if files.iter().any(|file| !file.path.is_file()) {
        print_skip(progress_bar, "Extracted file deleted meanwhile, skipping");
        return Ok(None);
    }
    if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
        .await
        .is_empty()
    {
        // a slow or failed deletion neither holds the write lock nor stops the run
        transaction.rollback().await?;
        print_skip(progress_bar, "CHD has children, skipping");
        delete_or_warn(progress_bar, files).await;
        return Ok(None);
    }
    Ok(Some(transaction))
}

/// The tail every conversion shares: verifies the new file when `check` is
/// set, deleting it and leaving the row alone when it fails, prints the diff
/// against `source` when `diff` is set, then points `romfile_id`'s row, its
/// parent CHD now `parent_id`, at the new file and deletes `source`. When
/// `rename_to_source` is set the new file replaces `source` in place instead.
/// The writes alone are in a transaction, as in [`persist_game`].
#[allow(clippy::too_many_arguments)]
async fn finish_conversion<T: Check + GetRomfile>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    target: &T,
    romfile_id: i64,
    parent_id: Option<i64>,
    source: &CommonRomfile,
    check: Option<(&Option<Header>, &[&Rom])>,
    diff: Option<&[&Rom]>,
    rename_to_source: bool,
) -> Result<()> {
    if let Some((header, roms)) = check
        && !passes_check(connection, progress_bar, header, roms, target).await?
    {
        return Ok(());
    }
    if let Some(roms) = diff {
        print_diff(
            connection,
            progress_bar,
            roms,
            &[source],
            &[target.romfile()],
        )
        .await?;
    }
    let (romfile, leftovers) = if rename_to_source {
        // replaces the source in one step, perhaps by a long copy
        let romfile = target.romfile();
        (
            romfile.rename(progress_bar, &source.path, false).await?,
            Leftovers::default(),
        )
    } else {
        (target.romfile().clone(), Leftovers::of(&[source]))
    };
    let mut transaction = begin_immediate_transaction(connection).await;
    romfile
        .update(&mut transaction, progress_bar, romfile_id)
        .await?;
    update_romfile_parent(&mut transaction, romfile_id, parent_id).await;
    leftovers
        .commit_then_delete(transaction, progress_bar)
        .await
}

/// Checks and persists a single-source conversion to a file without a parent
/// through `finish_conversion`, `roms` being all the source holds.
#[allow(clippy::too_many_arguments)]
async fn check_and_persist<T: Check + GetRomfile>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[&Rom],
    source_romfile: &CommonRomfile,
    target: &T,
    romfile_id: i64,
    check: bool,
    header: &Option<Header>,
    diff: bool,
    rename_to_source: bool,
) -> Result<()> {
    finish_conversion(
        connection,
        progress_bar,
        target,
        romfile_id,
        None,
        source_romfile,
        check.then_some((header, roms)),
        diff.then_some(roms),
        rename_to_source,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn to_xso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    recompress: bool,
    diff: bool,
    check: bool,
    header: &Option<Header>,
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
    let (mut chds, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);
    // make sure children are converted before parents
    let lineage = ChdLineage::load(connection, &chds, &romfiles_by_id).await?;
    lineage.sort(&mut chds);

    // partition XSOs of the same type
    let (same_xsos, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[xso_type.extension()]);

    // partition XSOs of the opposite type
    let (opposite_xsos, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[xso_type.opposite().extension()]);

    // drop others
    drop(others);

    // convert archives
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
        let xso_romfile = decoded
            .inner
            .as_iso()?
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &xso_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert ISOs
    let format = xso_type.extension().to_uppercase();
    for roms in isos.values() {
        if skip_gdi_game(connection, progress_bar, roms, &format).await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(connection, romfile).await?;
        let xso_romfile = decoded
            .inner
            .as_iso()?
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &xso_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert CHDs
    for roms in chds.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        if !find_romfiles_by_parent_id(connection, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let Some(decoded) = chd_to_iso(connection, progress_bar, romfile, &tmp_directory).await?
        else {
            continue;
        };
        let xso_romfile = decoded
            .inner
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &xso_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert XSOs of the opposite type
    for roms in opposite_xsos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = xso_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
        let xso_romfile = decoded
            .inner
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &xso_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // recompress XSOs of the same type
    if recompress {
        for roms in same_xsos.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let rom = roms.first().unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let decoded = xso_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
            let new_xso_romfile = decoded
                .inner
                .to_xso(progress_bar, &tmp_directory.path(), xso_type)
                .await?;
            check_and_persist(
                connection,
                progress_bar,
                &[rom],
                &decoded.source,
                &new_xso_romfile,
                romfile.id,
                check,
                header,
                diff,
                true,
            )
            .await?;
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn to_nsz(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    recompress: bool,
    diff: bool,
    check: bool,
    header: &Option<Header>,
) -> Result<()> {
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition NSPs
    let (nsps, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSP_EXTENSION]);

    // partition NSZs
    let (nszs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSZ_EXTENSION]);

    // drop others
    drop(others);

    // convert archives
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
        let nsz_romfile = decoded
            .inner
            .as_nsp()?
            .to_nsz(progress_bar, &decoded.source.path.parent().unwrap())
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &nsz_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert NSPs
    for roms in nsps.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(connection, romfile).await?;
        let nsz_romfile = decoded
            .inner
            .as_nsp()?
            .to_nsz(progress_bar, &decoded.source.path.parent().unwrap())
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &nsz_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // recompress NSZs
    if recompress {
        for roms in nszs.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let rom = roms.first().unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let decoded = nsz_to_nsp(connection, progress_bar, romfile, &tmp_directory).await?;
            let new_nsz_romfile = decoded
                .inner
                .to_nsz(progress_bar, &tmp_directory.path())
                .await?;
            check_and_persist(
                connection,
                progress_bar,
                &[rom],
                &decoded.source,
                &new_nsz_romfile,
                romfile.id,
                check,
                header,
                diff,
                true,
            )
            .await?;
        }
    }

    Ok(())
}

/// The Wii U disc formats a disc converts between, besides archives: a WUD,
/// as `.wud` or Redump's `.iso`, and a WUX (legacy lossless WUAs also
/// convert out).
const WUD_EXTENSIONS: &[&str] = &[WUD_EXTENSION, ISO_EXTENSION];

/// Whether an archive holds a single WUD, by its rom's name.
fn holds_one_wud(roms: &[Rom]) -> bool {
    roms.len() == 1
        && WUD_EXTENSIONS.iter().any(|extension| {
            roms[0]
                .name
                .to_lowercase()
                .ends_with(&format!(".{extension}"))
        })
}

/// WUD or lossless WUA to WUX. A WUX has no settings, so recompressing one
/// would change nothing.
async fn to_wux(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    diff: bool,
    check: bool,
    header: &Option<Header>,
) -> Result<()> {
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition WUDs
    let (wuds, others) = partition_games_by_extensions(others, &romfiles_by_id, WUD_EXTENSIONS);

    // partition WUAs
    let (wuas, others) = partition_games_by_extensions(others, &romfiles_by_id, &[WUA_EXTENSION]);

    // drop others
    drop(others);

    // convert archives
    for roms in archives.values() {
        if !holds_one_wud(roms) {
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
        let Ok(wud_romfile) = decoded.inner.as_wud() else {
            continue;
        };
        let wux_romfile = wud_romfile
            .to_wux(progress_bar, &decoded.source.path.parent().unwrap())
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &wux_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert WUDs and WUAs
    for roms in wuds.values().chain(wuas.values()) {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(connection).await?;
        let directory = source.path.parent().unwrap().to_path_buf();
        let wux_romfile = match has_extension(&source.path, WUA_EXTENSION) {
            true => {
                source
                    .clone()
                    .as_wua()?
                    .to_wux(progress_bar, &directory)
                    .await?
            }
            false => match source.clone().as_wud() {
                Ok(wud_romfile) => wud_romfile.to_wux(progress_bar, &directory).await?,
                Err(_) => continue,
            },
        };
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &source,
            &wux_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    Ok(())
}

/// Whether a game's `roms` count more CUE sheets than the `held` that go into
/// its ORE, warning that it is skipped: the conversion would delete the others.
fn skip_extra_sheet(progress_bar: &ProgressBar, roms: &[Rom], held: usize) -> bool {
    let extra = roms
        .iter()
        .filter(|rom| rom.name.ends_with(CUE_EXTENSION))
        .nth(held);
    if let Some(rom) = extra {
        print_warning(
            progress_bar,
            &format!("An ORE would leave out \"{}\", skipping", rom.name),
        );
    }
    extra.is_some()
}

#[allow(clippy::too_many_arguments)]
async fn to_ore(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    recompress: bool,
    diff: bool,
    check: bool,
    header: &Option<Header>,
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
    platform: Option<&'static str>,
    mut sink: Option<&mut StoreSink>,
) -> Result<()> {
    // partition games of several ROMs, of a system ore-rs takes whole: one
    // ORE a game, its ROMs gathered from wherever they are, archives, loose
    // files or OREs of one ROM each, as earlier versions wrote them; one
    // already is left to recompressing
    let (sets, roms_by_game_id): (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) =
        roms_by_game_id.into_iter().partition(|(_, roms)| {
            platform.is_some()
                && roms.len() > 1
                && !roms.iter().all(|rom| {
                    rom.romfile_id == roms[0].romfile_id
                        && has_extension(
                            Path::new(&romfiles_by_id[&rom.romfile_id.unwrap()].path),
                            ORE_EXTENSION,
                        )
                })
        });

    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition CUE/BINs
    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    // partition ISOs
    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    // partition RVZs
    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    // partition CHDs
    let (mut chds, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);
    // make sure children are converted before parents
    let lineage = ChdLineage::load(connection, &chds, &romfiles_by_id).await?;
    lineage.sort(&mut chds);

    // partition OREs
    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);
    let ores = by_ore(ores, &romfiles_by_id);

    // partition Wii U WUXs and WUAs
    let (wuxs, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[WUX_EXTENSION, WUA_EXTENSION]);

    // partition Wii U titles, the files of their NUS folders
    let (titles, others): (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) = others
        .into_iter()
        .partition(|(_, roms)| roms.iter().any(|rom| is_tmd_name(&rom.name)));

    // partition PlayStation Network packages: a DAT entry's PKG, its
    // licence riding with it when the DAT lists one and it is there
    let (psns, others) = partition_games_by_extensions(others, &romfiles_by_id, &[PKG_EXTENSION]);

    // partition cartridges' ROMs: every other game's, of a system ore-rs
    // knows as a cartridge
    let (cartridges, others) = if platform.is_some() {
        (others, IndexMap::new())
    } else {
        partition_games_by_extensions(others, &romfiles_by_id, &ORE_CARTRIDGE_EXTENSIONS)
    };

    // drop others
    drop(others);

    // the games written into the store, until it is committed
    let mut pending = Vec::new();

    // convert games of several ROMs, each one ORE
    'sets: for (game_id, roms) in &sets {
        let platform = platform.expect("a set is of a system ore-rs takes whole");
        let game = find_game_by_id(connection, *game_id).await;
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        // Every ROM under its name, in a folder named after the game
        let mut folder = tmp_directory.path().join(&game.name);
        create_directory(progress_bar, &folder, true).await?;
        let mut sources: Vec<(i64, CommonRomfile)> = Vec::new();
        for rom in roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let source = romfile.as_common(&mut transaction).await?;
            if has_extension(&source.path, ZIP_EXTENSION)
                || has_extension(&source.path, SEVENZIP_EXTENSION)
            {
                let Some(decoded) =
                    archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory)
                        .await?
                else {
                    continue 'sets;
                };
                decoded
                    .inner
                    .rename(progress_bar, &folder.join(&rom.name), true)
                    .await?;
            } else if has_extension(&source.path, ORE_EXTENSION) {
                source
                    .clone()
                    .as_ore()?
                    .to_rom(progress_bar, &folder, &rom.name)
                    .await?;
            } else {
                copy_file(progress_bar, &source.path, &folder.join(&rom.name), true).await?;
            }
            if !sources.iter().any(|(id, _)| *id == romfile.id) {
                sources.push((romfile.id, source));
            }
        }
        drop(transaction);
        // Beside its ROMs, or beside the folder they have to themselves
        let directory = first_outside_trash(roms, &romfiles_by_id)
            .as_common(connection)
            .await?
            .path
            .parent()
            .unwrap()
            .to_path_buf();
        let own_folder = directory
            .file_name()
            .is_some_and(|name| *name == *DISC_REGEX.replace(&game.name, ""));
        let destination = match own_folder {
            true => directory.parent().unwrap().to_path_buf(),
            false => directory.clone(),
        };
        // A file already under the game's name, as an ORE of its first ROM
        // an earlier version wrote, is replaced once the game is in
        let path = destination.join(format!("{}.{ORE_EXTENSION}", game.name));
        if path.exists() {
            let renamed = tmp_directory.path().join(format!("{}.set", game.name));
            tokio::fs::rename(&folder, &renamed).await?;
            folder = renamed;
        }
        let Some(ore) = skip_unsupported(
            progress_bar,
            rom_set_to_ore(
                progress_bar,
                &folder,
                &destination,
                compression_algorithm,
                profile,
                platform,
                sink.as_deref_mut(),
            )
            .await,
        )?
        else {
            continue;
        };
        persist_or_queue(
            connection,
            progress_bar,
            sink.as_deref_mut(),
            &mut pending,
            Pending::Set {
                roms: roms.iter().collect(),
                sources,
                ore,
                path,
                folder: own_folder.then_some(directory),
            },
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert PlayStation Network packages: the DAT entry's PKG, its
    // licence as its second member when the DAT lists one and the library
    // has it; one without its licence converts on its own
    for (game_id, roms) in &psns {
        // an entry holding more than the package and its licence is not
        // one ore-rs can take whole
        if roms.iter().any(|rom| {
            let path = Path::new(&romfiles_by_id[&rom.romfile_id.unwrap()].path);
            !has_extension(path, PKG_EXTENSION) && !has_extension(path, RAP_EXTENSION)
        }) {
            continue;
        }
        let game = find_game_by_id(connection, *game_id).await;
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        // the entry's files under the names the DAT gives them, in a
        // folder named after the entry
        let mut folder = tmp_directory.path().join(&game.name);
        create_directory(progress_bar, &folder, true).await?;
        let mut sources: Vec<(i64, CommonRomfile)> = Vec::new();
        for rom in roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let source = romfile.as_common(&mut transaction).await?;
            copy_file(progress_bar, &source.path, &folder.join(&rom.name), true).await?;
            if !sources.iter().any(|(id, _)| *id == romfile.id) {
                sources.push((romfile.id, source));
            }
        }
        drop(transaction);
        // the ORE beside the files it was made from
        let directory = first_outside_trash(roms, &romfiles_by_id)
            .as_common(connection)
            .await?
            .path
            .parent()
            .unwrap()
            .to_path_buf();
        let path = directory.join(format!("{}.{ORE_EXTENSION}", game.name));
        // a file already under the entry's name, which a failed run may
        // have left, is replaced once the entry is in
        if path.exists() {
            let renamed = tmp_directory.path().join(format!("{}.psn", game.name));
            tokio::fs::rename(&folder, &renamed).await?;
            folder = renamed;
        }
        let Some(ore) = skip_unsupported(
            progress_bar,
            psn_to_ore(
                progress_bar,
                &folder,
                &directory,
                compression_algorithm,
                profile,
                sink.as_deref_mut(),
            )
            .await,
        )?
        else {
            continue;
        };
        persist_or_queue(
            connection,
            progress_bar,
            sink.as_deref_mut(),
            &mut pending,
            Pending::Set {
                roms: roms.iter().collect(),
                sources,
                ore,
                path,
                folder: None,
            },
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert archives holding an ISO, a cartridge's ROM, a cue sheet and
    // its tracks, or a Wii U title's NUS folder
    for roms in archives.values() {
        if roms.iter().any(|rom| is_tmd_name(&rom.name)) {
            let rom = roms.first().unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let tmp_directory = create_tmp_directory(connection).await?;
            let mut transaction = begin_transaction(connection).await;
            let archive = romfile.as_common(&mut transaction).await?;
            drop(transaction);
            let files = archive.as_archive(progress_bar, None).await?;
            let game = find_game_by_id(connection, rom.game_id).await;
            let roms: Vec<&Rom> = roms.iter().collect();
            if find_archived_roms(
                connection,
                progress_bar,
                &archive.path,
                &files,
                &roms,
                &game,
            )
            .await
            .is_none()
            {
                continue;
            }
            // Every file, its ticket too, which no DAT lists, in a folder
            // named after the archive
            let folder = tmp_directory.path().join(archive.path.file_stem().unwrap());
            create_directory(progress_bar, &folder, true).await?;
            for file in files {
                file.to_common(progress_bar, &folder).await?;
            }
            let ore_romfile = title_to_ore(
                connection,
                progress_bar,
                &folder,
                None,
                archive.path.parent().unwrap(),
                compression_algorithm,
                profile,
                sink.as_deref_mut(),
                &mut pending,
                check,
                header,
                diff,
            )
            .await?;
            if check && !passes_check(connection, progress_bar, header, &roms, &ore_romfile).await?
            {
                continue;
            }
            let mut transaction = begin_immediate_transaction(connection).await;
            let (_, leftovers) = persist_title(
                &mut transaction,
                progress_bar,
                &roms,
                &[(romfile.id, archive)],
                &ore_romfile,
                None,
                diff,
            )
            .await?;
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
            continue;
        }
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let single = (roms.len() == 1).then(|| roms.first().unwrap().name.as_str());
        let iso = single.is_some_and(|name| name.ends_with(ISO_EXTENSION));
        let cartridge = single.is_some_and(|name| platform.is_some() || is_cartridge(name));
        let cd = cue_roms.len() == 1 && !bin_roms.is_empty();
        if !iso && !cartridge && !cd {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        if iso || cartridge {
            let Some(decoded) =
                archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory)
                    .await?
            else {
                continue;
            };
            let destination = decoded.source.path.parent().unwrap().to_path_buf();
            let ore_romfile = if iso {
                decoded
                    .inner
                    .as_iso()?
                    .to_ore_into(
                        progress_bar,
                        &destination,
                        compression_algorithm,
                        profile,
                        sink.as_deref_mut(),
                        ps3::disc_keys(&mut transaction, progress_bar, rom.game_id).await,
                    )
                    .await
            } else {
                decoded
                    .inner
                    .to_ore_rom(
                        progress_bar,
                        &destination,
                        compression_algorithm,
                        profile,
                        platform,
                        sink.as_deref_mut(),
                    )
                    .await
            };
            let Some(ore_romfile) = skip_unsupported(progress_bar, ore_romfile)? else {
                continue;
            };
            drop(transaction);
            persist_or_queue(
                connection,
                progress_bar,
                sink.as_deref_mut(),
                &mut pending,
                Pending::Game {
                    rom,
                    source: decoded.source,
                    ore: ore_romfile,
                    romfile_id: romfile.id,
                },
                check,
                header,
                diff,
            )
            .await?;
            continue;
        }
        let Some(decoded) = archive_to_cue_bin(
            &mut transaction,
            progress_bar,
            cue_roms.first().unwrap(),
            &bin_roms,
            romfile,
            &tmp_directory,
        )
        .await?
        else {
            continue;
        };
        if skip_unnamed_bin(
            &mut transaction,
            progress_bar,
            rom.game_id,
            &decoded.inner,
            "ORE",
        )
        .await?
        {
            continue;
        }
        let ore_romfile = decoded
            .inner
            .to_ore(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                compression_algorithm,
                profile,
            )
            .await?;
        drop(transaction);
        let roms: Vec<&Rom> = roms.iter().collect();
        check_and_persist(
            connection,
            progress_bar,
            &roms,
            &decoded.source,
            &ore_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert CUE/BINs, the cue sheet into the ORE with its tracks
    for roms in cue_bins.values() {
        if skip_extra_sheet(progress_bar, roms, 1) {
            continue;
        }
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let cue_bin_romfile = assemble_cue_bin(
            connection,
            &romfiles_by_id,
            cue_roms.first().unwrap(),
            &bin_roms,
        )
        .await?;
        if skip_unnamed_bin(
            connection,
            progress_bar,
            roms[0].game_id,
            &cue_bin_romfile,
            "ORE",
        )
        .await?
        {
            continue;
        }
        let ore_romfile = cue_bin_romfile
            .to_ore(
                progress_bar,
                &cue_bin_romfile.cue_romfile.path.parent().unwrap(),
                compression_algorithm,
                profile,
            )
            .await?;
        let roms: Vec<&Rom> = roms.iter().collect();

        if check && !passes_check(connection, progress_bar, header, &roms, &ore_romfile).await? {
            continue;
        }
        let mut transaction = begin_immediate_transaction(connection).await;

        if diff {
            let romfiles = [
                std::slice::from_ref(&cue_bin_romfile.cue_romfile),
                cue_bin_romfile.bin_romfiles.as_slice(),
            ]
            .concat();
            print_diff(
                &mut transaction,
                progress_bar,
                &roms,
                &romfiles.iter().collect::<Vec<&CommonRomfile>>(),
                &[&ore_romfile.romfile],
            )
            .await?;
        }

        let ore_system_id = find_game_by_id(&mut transaction, roms[0].game_id)
            .await
            .system_id;
        let ore_romfile_id = ore_romfile
            .romfile
            .create(
                &mut transaction,
                progress_bar,
                RomfileType::Romfile,
                Some(ore_system_id),
            )
            .await?;
        let mut leftovers = Leftovers::default();
        for rom in roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            update_rom_romfile(&mut transaction, rom.id, Some(ore_romfile_id)).await;
            delete_romfile_by_id(&mut transaction, romfile.id).await;
            leftovers
                .files
                .push(romfile.as_common(&mut transaction).await?);
        }

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert ISOs
    for roms in isos.values() {
        if skip_gdi_game(connection, progress_bar, roms, "ORE").await {
            continue;
        }
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(&mut transaction, romfile).await?;
        let Some(ore_romfile) = skip_unsupported(
            progress_bar,
            decoded
                .inner
                .as_iso()?
                .to_ore_into(
                    progress_bar,
                    &decoded.source.path.parent().unwrap(),
                    compression_algorithm,
                    profile,
                    sink.as_deref_mut(),
                    ps3::disc_keys(&mut transaction, progress_bar, rom.game_id).await,
                )
                .await,
        )?
        else {
            continue;
        };
        drop(transaction);
        persist_or_queue(
            connection,
            progress_bar,
            sink.as_deref_mut(),
            &mut pending,
            Pending::Game {
                rom,
                source: decoded.source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            },
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert RVZs, through the ISO they hold
    for roms in rvzs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = rvz_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
        let Some(ore_romfile) = skip_unsupported(
            progress_bar,
            decoded
                .inner
                .to_ore_into(
                    progress_bar,
                    &decoded.source.path.parent().unwrap(),
                    compression_algorithm,
                    profile,
                    sink.as_deref_mut(),
                    Vec::new(),
                )
                .await,
        )?
        else {
            continue;
        };
        drop(transaction);
        persist_or_queue(
            connection,
            progress_bar,
            sink.as_deref_mut(),
            &mut pending,
            Pending::Game {
                rom,
                source: decoded.source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            },
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert cartridges' ROMs, a game's one
    let loose: Vec<&Rom> = cartridges
        .values()
        .filter(|roms| roms.len() == 1)
        .flatten()
        .collect();
    for rom in loose {
        let mut transaction = begin_transaction(connection).await;
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(&mut transaction, romfile).await?;
        let Some(ore_romfile) = skip_unsupported(
            progress_bar,
            decoded
                .inner
                .to_ore_rom(
                    progress_bar,
                    &decoded.source.path.parent().unwrap(),
                    compression_algorithm,
                    profile,
                    platform,
                    sink.as_deref_mut(),
                )
                .await,
        )?
        else {
            continue;
        };
        drop(transaction);
        persist_or_queue(
            connection,
            progress_bar,
            sink.as_deref_mut(),
            &mut pending,
            Pending::Game {
                rom,
                source: decoded.source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            },
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert Wii U WUXs, and lossless WUAs once their disc is rebuilt
    for roms in wuxs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let source = romfile.as_common(&mut transaction).await?;
        let wux = match has_extension(&source.path, WUA_EXTENSION) {
            true => {
                source
                    .clone()
                    .as_wua()?
                    .to_wux(progress_bar, &tmp_directory.path())
                    .await?
                    .romfile
                    .path
            }
            false => source.path.clone(),
        };
        let ore_romfile = wiiu_to_ore(
            progress_bar,
            &wux,
            None,
            source.path.parent().unwrap(),
            compression_algorithm,
            profile,
            sink.as_deref_mut(),
        )
        .await?;
        drop(transaction);
        persist_or_queue(
            connection,
            progress_bar,
            sink.as_deref_mut(),
            &mut pending,
            Pending::Game {
                rom,
                source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            },
            check,
            header,
            diff,
        )
        .await?;
    }

    // convert Wii U and 3DS titles, each NUS folder an ORE beside it, its
    // ticket in it; a 3DS title's CIA, unpacked into one, an ORE beside it
    for roms in titles.values() {
        let mut transaction = begin_transaction(connection).await;
        let mut sources = Vec::with_capacity(roms.len());
        for rom in roms {
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            sources.push((romfile.id, romfile.as_common(&mut transaction).await?));
        }
        drop(transaction);
        // A CIA's ROMs share its file
        sources.dedup_by_key(|(id, _)| *id);
        let cia = match sources.as_slice() {
            [(_, source)] if has_extension(&source.path, CIA_EXTENSION) => {
                Some(source.path.clone())
            }
            _ => None,
        };
        // Its title as the CDN delivers it, named after the CIA, which the
        // ORE is then too
        let mut ctr_names = HashMap::new();
        let staged = match &cia {
            Some(path) => {
                let tmp_directory = create_tmp_directory(connection).await?;
                let folder = tmp_directory.path().join(path.file_stem().unwrap());
                tokio::fs::create_dir(&folder).await?;
                let files = super::cia::extract_title(progress_bar, path, &folder, true).await?;
                // Keep the content IDs on disk for the TMD lookup. DAT names
                // can even be a permutation of those IDs.
                let mut unmatched: Vec<_> = roms.iter().collect();
                let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
                let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
                for file in files {
                    let hashes =
                        hash_file_multi(&file, progress_bar, true, need_md5, need_sha1).await?;
                    if let Some(index) = unmatched.iter().position(|rom| {
                        archive::rom_matches_hashes(
                            rom,
                            hashes.size,
                            hashes.crc.as_deref().unwrap_or_default(),
                            hashes.md5.as_deref(),
                            hashes.sha1.as_deref(),
                        )
                    }) {
                        let rom = unmatched.swap_remove(index);
                        let name = file
                            .file_name()
                            .context("Missing CIA filename")?
                            .to_string_lossy();
                        ctr_names.insert(name.into_owned(), rom.name.clone());
                    }
                }
                if let Some(rom) = unmatched.first() {
                    bail!(
                        "No matching file for \"{}\" in CIA {}",
                        rom.name,
                        path.display()
                    );
                }
                Some((tmp_directory, folder))
            }
            None => None,
        };
        let (folder, destination) = match (&staged, &cia) {
            (Some((_, folder)), Some(path)) => {
                (folder.clone(), path.parent().unwrap().to_path_buf())
            }
            _ => {
                // Loose in one folder, every one of them
                let folder = sources[0].1.path.parent().unwrap().to_path_buf();
                if sources
                    .iter()
                    .any(|(_, source)| source.path.parent() != Some(folder.as_path()))
                {
                    print_skip(progress_bar, "Title files not in one folder, skipping");
                    continue;
                }
                let destination = folder.parent().unwrap().to_path_buf();
                (folder, destination)
            }
        };
        let ore_romfile = title_to_ore(
            connection,
            progress_bar,
            &folder,
            cia.is_some().then_some(ctr_names),
            &destination,
            compression_algorithm,
            profile,
            sink.as_deref_mut(),
            &mut pending,
            check,
            header,
            diff,
        )
        .await?;
        let roms: Vec<&Rom> = roms.iter().collect();
        if check && !passes_check(connection, progress_bar, header, &roms, &ore_romfile).await? {
            continue;
        }
        let mut transaction = begin_immediate_transaction(connection).await;
        let (_, leftovers) = persist_title(
            &mut transaction,
            progress_bar,
            &roms,
            &sources,
            &ore_romfile,
            // a CIA's folder is the system's, never the title's alone
            cia.is_none().then_some(folder.as_path()),
            diff,
        )
        .await?;
        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert CHDs: a DVD's ISO, or a CD's tracks with the cue sheet beside it
    for roms in chds.values() {
        // leave arcade CHDs untouched
        if roms.iter().any(|rom| rom.disk) {
            continue;
        }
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
        if !find_romfiles_by_parent_id(connection, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let chd_romfile = romfile_as_chd(connection, romfile).await?;
        // an ISO's ORE holds no cue sheet
        let sheets = usize::from(chd_romfile.chd_type != ChdType::Dvd);
        if skip_extra_sheet(progress_bar, roms, sheets) {
            continue;
        }
        let ore_romfile = match chd_romfile.chd_type {
            ChdType::Dvd => {
                let ore_romfile = chd_romfile
                    .to_iso(progress_bar, &tmp_directory.path())
                    .await?
                    .to_ore(
                        progress_bar,
                        &chd_romfile.romfile.path.parent().unwrap(),
                        compression_algorithm,
                        profile,
                    )
                    .await;
                let Some(ore_romfile) = skip_unsupported(progress_bar, ore_romfile)? else {
                    continue;
                };
                ore_romfile
            }
            ChdType::Cd => {
                let Some(cue_rom) = cue_rom_or_skip(progress_bar, cue_rom, romfile) else {
                    continue;
                };
                // the DAT's cue sheet, beside the tracks under its names
                let cue_romfile = romfiles_by_id
                    .get(&cue_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(connection)
                    .await?;
                let extracted = chd_romfile
                    .to_cue_bin(progress_bar, &tmp_directory.path(), None, &bin_roms, true)
                    .await?;
                extracted.cue_romfile.delete(progress_bar, true).await?;
                let mut bin_romfiles = vec![];
                for (bin_romfile, bin_rom) in extracted.bin_romfiles.into_iter().zip(&bin_roms) {
                    bin_romfiles.push(
                        bin_romfile
                            .rename(
                                progress_bar,
                                &tmp_directory.path().join(&bin_rom.name),
                                true,
                            )
                            .await?,
                    );
                }
                let cue_path = tmp_directory.path().join(&cue_rom.name);
                tokio::fs::copy(&cue_romfile.path, &cue_path).await?;
                CommonRomfile::from_path(&cue_path)?
                    .as_cue_bin(bin_romfiles)?
                    .to_ore(
                        progress_bar,
                        &chd_romfile.romfile.path.parent().unwrap(),
                        compression_algorithm,
                        profile,
                    )
                    .await?
            }
            _ => {
                print_skip(progress_bar, "Unsupported CHD type, skipping");
                continue;
            }
        };
        let roms: Vec<&Rom> = roms.iter().collect();
        if check && !passes_check(connection, progress_bar, header, &roms, &ore_romfile).await? {
            continue;
        }
        if diff {
            print_diff(
                connection,
                progress_bar,
                &roms,
                &[&chd_romfile.romfile],
                &[&ore_romfile.romfile],
            )
            .await?;
        }
        let mut transaction = begin_immediate_transaction(connection).await;
        ore_romfile
            .romfile
            .update(&mut transaction, progress_bar, romfile.id)
            .await?;
        update_romfile_parent(&mut transaction, romfile.id, None).await;
        let mut leftovers = Leftovers::of(&[&chd_romfile.romfile]);
        // the cue sheet is in the ORE now
        if let Some(cue_rom) = cue_rom {
            let cue_romfile = romfiles_by_id.get(&cue_rom.romfile_id.unwrap()).unwrap();
            update_rom_romfile(&mut transaction, cue_rom.id, Some(romfile.id)).await;
            delete_romfile_by_id(&mut transaction, cue_romfile.id).await;
            leftovers
                .files
                .push(cue_romfile.as_common(&mut transaction).await?);
        }

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // recompress OREs
    if recompress {
        for roms in ores.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let romfile = romfiles_by_id
                .get(&roms.first().unwrap().romfile_id.unwrap())
                .unwrap();
            let source = romfile.as_common(connection).await?.as_ore()?;
            let new_ore_romfile = if source.is_title()? {
                // its NUS folder, under the ORE's name, written again: with
                // the ticket kept for it since, if the ORE has none
                let folder = tmp_directory
                    .path()
                    .join(source.romfile.path.file_stem().unwrap());
                source.extract_files(progress_bar, &folder).await?;
                title_to_ore(
                    connection,
                    progress_bar,
                    &folder,
                    None,
                    tmp_directory.path(),
                    compression_algorithm,
                    profile,
                    None,
                    &mut pending,
                    check,
                    header,
                    diff,
                )
                .await?
            } else if source.is_set()? {
                // its ROMs, under the ORE's name, written again
                let folder = tmp_directory
                    .path()
                    .join(source.romfile.path.file_stem().unwrap());
                source.extract_files(progress_bar, &folder).await?;
                rom_set_to_ore(
                    progress_bar,
                    &folder,
                    tmp_directory.path(),
                    compression_algorithm,
                    profile,
                    platform.context("A game of several ROMs of a system ORE takes no ROMs of")?,
                    None,
                )
                .await?
            } else if source.is_cd()? {
                source
                    .to_cue_bin_files(progress_bar, &tmp_directory.path(), None)
                    .await?
                    .to_ore(
                        progress_bar,
                        &tmp_directory.path(),
                        compression_algorithm,
                        profile,
                    )
                    .await?
            } else if source.is_rom()? {
                let rom = roms.first().unwrap();
                source
                    .to_rom(progress_bar, &tmp_directory.path(), &rom.name)
                    .await?
                    .to_ore_rom(
                        progress_bar,
                        &tmp_directory.path(),
                        compression_algorithm,
                        profile,
                        platform,
                        None,
                    )
                    .await?
            } else {
                source
                    .to_iso(progress_bar, &tmp_directory.path())
                    .await?
                    .to_ore(
                        progress_bar,
                        &tmp_directory.path(),
                        compression_algorithm,
                        profile,
                    )
                    .await?
            };
            let roms: Vec<&Rom> = roms.iter().collect();
            finish_conversion(
                connection,
                progress_bar,
                &new_ore_romfile,
                romfile.id,
                None,
                &source.romfile,
                check.then_some((header, roms.as_slice())),
                diff.then_some(roms.as_slice()),
                true,
            )
            .await?;
        }
    }

    // the games written into the store, once it is committed
    if let Some(sink) = sink {
        persist_pending(
            connection,
            progress_bar,
            sink,
            &mut pending,
            check,
            header,
            diff,
        )
        .await?;
    }

    Ok(())
}

/// A game converted, yet to be checked and persisted, which one written into
/// the store is once its batch is committed: its ORE, of one file or of a set
/// of several.
enum Pending<'a> {
    Game {
        rom: &'a Rom,
        source: CommonRomfile,
        ore: OreRomfile,
        romfile_id: i64,
    },
    /// A game of several ROMs, from the files `sources`, by romfile ID:
    /// its ORE, to be named `path`, and the folder its ROMs had to
    /// themselves, if any.
    Set {
        roms: Vec<&'a Rom>,
        sources: Vec<(i64, CommonRomfile)>,
        ore: OreRomfile,
        path: PathBuf,
        folder: Option<PathBuf>,
    },
}

/// What converting an image or a set to an ORE ends with: `game` checked and
/// persisted now, or, written into `sink`'s store, queued in `pending` until its batch
/// is committed, which is now too when the store commits a game at a time.
#[allow(clippy::too_many_arguments)]
async fn persist_or_queue<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    sink: Option<&mut StoreSink>,
    pending: &mut Vec<Pending<'a>>,
    game: Pending<'a>,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<()> {
    let Some(sink) = sink else {
        return persist_game(connection, progress_bar, game, check, header, diff).await;
    };
    pending.push(game);
    if sink.per_game {
        persist_pending(connection, progress_bar, sink, pending, check, header, diff).await?;
    }
    Ok(())
}

/// Commit `sink`, landing the thin OREs of `pending`, then check and
/// persist each game a transaction at a time, as a standalone ORE is.
async fn persist_pending(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    sink: &mut StoreSink,
    pending: &mut Vec<Pending<'_>>,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<()> {
    sink.commit(progress_bar).await?;
    for game in pending.drain(..) {
        persist_game(connection, progress_bar, game, check, header, diff).await?;
    }
    Ok(())
}

/// Whether `target` holds its `roms`; one that does not is deleted. To be asked
/// before the transaction that persists it begins: decoding a file takes long
/// enough for another connection's commit to stale the snapshot the writes
/// would follow, or for its writes to time out waiting for the lock.
async fn passes_check<T: Check + GetRomfile>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    roms: &[&Rom],
    target: &T,
) -> Result<bool> {
    if target
        .check(connection, progress_bar, header, roms)
        .await
        .is_ok()
    {
        return Ok(true);
    }
    print_error(progress_bar, "Integrity check failed, reverting conversion");
    target.romfile().delete(progress_bar, false).await?;
    Ok(false)
}

/// Check and persist `game` in a transaction of its own, then delete the
/// files it was made from, which are kept when it fails its check.
async fn persist_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game: Pending<'_>,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<()> {
    match game {
        Pending::Game {
            rom,
            source,
            ore,
            romfile_id,
        } => {
            check_and_persist(
                connection,
                progress_bar,
                &[rom],
                &source,
                &ore,
                romfile_id,
                check,
                header,
                diff,
                false,
            )
            .await
        }
        Pending::Set {
            ref roms, ref ore, ..
        } => {
            if check && !passes_check(connection, progress_bar, header, roms, ore).await? {
                return Ok(());
            }
            let mut transaction = begin_immediate_transaction(connection).await;
            persist_set(&mut transaction, progress_bar, game, diff)
                .await?
                .commit_then_delete(transaction, progress_bar)
                .await
        }
    }
}

/// Persist a game of several ROMs, `set`, its ORE already checked, as a title
/// is: its ROMs point at it, the files it was made from are left over for the
/// caller to delete once committed, and the ORE is named after the game,
/// replacing a source already under that name.
async fn persist_set(
    transaction: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    set: Pending<'_>,
    diff: bool,
) -> Result<Leftovers> {
    let Pending::Set {
        roms,
        sources,
        ore,
        path,
        folder,
    } = set
    else {
        unreachable!("a set")
    };
    let (ore_romfile_id, mut leftovers) = persist_title(
        transaction,
        progress_bar,
        &roms,
        &sources,
        &ore,
        folder.as_deref(),
        diff,
    )
    .await?;
    if ore.romfile.path != path {
        // a source under the game's name, as an ORE of its first ROM an
        // earlier version wrote, is replaced by the rename in one step
        let replaced = leftovers.files.iter().position(|file| file.path == path);
        if path.exists() && replaced.is_none() {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" is taken, \"{}\" kept under its name",
                    path.display(),
                    ore.romfile
                ),
            );
        } else {
            ore.romfile
                .rename(progress_bar, &path, true)
                .await?
                .update(transaction, progress_bar, ore_romfile_id)
                .await?;
            if let Some(index) = replaced {
                leftovers.files.remove(index);
            }
        }
    }
    Ok(leftovers)
}

/// A Wii U title's NUS `folder` into an ORE in `destination_directory`;
/// into `sink`'s store when there is one, which is then committed with the
/// games pending, so the title's ORE is in place to be persisted. A folder
/// without its ticket takes the one kept for its title, if any, for the
/// time it is read.
#[allow(clippy::too_many_arguments)]
async fn title_to_ore(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    folder: &Path,
    ctr_names: Option<HashMap<String, String>>,
    destination_directory: &Path,
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
    mut sink: Option<&mut StoreSink>,
    pending: &mut Vec<Pending<'_>>,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<OreRomfile> {
    let mut borrowed = None;
    if wux_rs::ticket_path(folder).is_none()
        && let Some(tmd) = wux_rs::tmd_path(folder)
    {
        let title_id = wux_rs::parse_tmd(&std::fs::read(&tmd)?)?.title_id;
        if let Some(ticket) = stored_ticket(connection, title_id).await? {
            let path = folder.join("title.tik");
            std::fs::copy(&ticket, &path)?;
            borrowed = Some(path);
        }
    }
    let result = wiiu_to_ore(
        progress_bar,
        folder,
        ctr_names,
        destination_directory,
        compression_algorithm,
        profile,
        sink.as_deref_mut(),
    )
    .await;
    if let Some(path) = borrowed {
        std::fs::remove_file(path)?;
    }
    let ore_romfile = result?;
    if let Some(sink) = sink {
        persist_pending(connection, progress_bar, sink, pending, check, header, diff).await?;
    }
    Ok(ore_romfile)
}

/// Point the `roms` of a Wii U title, or of a set, at their ORE, already
/// checked, and drop the rows of the files it was made from, `sources`, by
/// romfile ID. The ORE's romfile ID and those files left over, with the
/// title's ticket when the ORE holds it and their `folder` once empty, for
/// the caller to delete once committed.
#[allow(clippy::too_many_arguments)]
async fn persist_title(
    transaction: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[&Rom],
    sources: &[(i64, CommonRomfile)],
    ore_romfile: &OreRomfile,
    folder: Option<&Path>,
    diff: bool,
) -> Result<(i64, Leftovers)> {
    let system_id = match roms.first() {
        Some(rom) => Some(find_game_by_id(transaction, rom.game_id).await.system_id),
        None => None,
    };
    if diff {
        print_diff(
            transaction,
            progress_bar,
            roms,
            &sources.iter().map(|(_, source)| source).collect::<Vec<_>>(),
            &[&ore_romfile.romfile],
        )
        .await?;
    }
    let ore_romfile_id = ore_romfile
        .romfile
        .create(transaction, progress_bar, RomfileType::Romfile, system_id)
        .await?;
    for rom in roms {
        update_rom_romfile(transaction, rom.id, Some(ore_romfile_id)).await;
    }
    for (romfile_id, _) in sources {
        delete_romfile_by_id(transaction, *romfile_id).await;
    }
    let mut files: Vec<CommonRomfile> = sources.iter().map(|(_, source)| source.clone()).collect();
    // the title's ticket, when no ROM names it, goes too once the ORE holds
    // it, as extracting it writes it back; kept when the ORE was written without
    if let Some(ticket) = folder.and_then(wux_rs::ticket_path)
        && !files.iter().any(|file| file.path == ticket)
        && ore_rs::Reader::inspect(&ore_romfile.romfile.path)
            .is_ok_and(|reader| reader.ticket().is_some())
    {
        files.push(CommonRomfile::from_path(&ticket)?);
    }
    let leftovers = Leftovers {
        files,
        folder: folder.map(Path::to_path_buf),
    };
    Ok((ore_romfile_id, leftovers))
}

/// Whether `name` is a cartridge's ROM ORE takes, by its extension.
fn is_cartridge(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ORE_CARTRIDGE_EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// The ORE written, or `None` for a disc ore-rs does not take, such as an
/// ISO of another system, which is skipped rather than failing the run.
fn skip_unsupported(
    progress_bar: &ProgressBar,
    result: Result<OreRomfile>,
) -> Result<Option<OreRomfile>> {
    match result {
        Err(error)
            if matches!(
                error.downcast_ref::<ore_rs::Error>(),
                Some(ore_rs::Error::Unsupported(_))
            ) =>
        {
            print_skip(progress_bar, &format!("{error:#}, skipping"));
            Ok(None)
        }
        result => result.map(Some),
    }
}

/// Pair a CD's files with the ROMs they are: the cue sheet with the cue's
/// ROM, each track with the ROM of its name.
fn files_for_roms(
    cue_bin_romfile: CueBinRomfile,
    roms: &[Rom],
) -> Result<Vec<(CommonRomfile, &Rom)>> {
    let mut files = vec![];
    let mut bin_romfiles = cue_bin_romfile.bin_romfiles;
    for rom in roms {
        if rom.name.ends_with(CUE_EXTENSION) {
            files.push((cue_bin_romfile.cue_romfile.clone(), rom));
            continue;
        }
        let Some(index) = bin_romfiles
            .iter()
            .position(|file| file.path.file_name().unwrap().to_str() == Some(&rom.name))
        else {
            bail!("\"{}\" is not in the ORE", rom.name);
        };
        files.push((bin_romfiles.swap_remove(index), rom));
    }
    Ok(files)
}

#[allow(clippy::too_many_arguments)]
async fn to_rvz(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    recompress: bool,
    diff: bool,
    check: bool,
    header: &Option<Header>,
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

    // convert archives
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
        let rvz_romfile = decoded
            .inner
            .as_iso()?
            .to_rvz(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                compression_algorithm,
                compression_level,
                block_size,
            )
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &rvz_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // convert ISOs
    for roms in isos.values() {
        if skip_gdi_game(connection, progress_bar, roms, "RVZ").await {
            continue;
        }
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(connection, romfile).await?;
        let rvz_romfile = decoded
            .inner
            .as_iso()?
            .to_rvz(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                compression_algorithm,
                compression_level,
                block_size,
            )
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &decoded.source,
            &rvz_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?;
    }

    // recompress RVZs
    if recompress {
        for roms in rvzs.values() {
            let tmp_directory = create_tmp_directory(connection).await?;

            for rom in roms {
                let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
                let decoded = rvz_to_iso(connection, progress_bar, romfile, &tmp_directory).await?;
                let new_rvz_romfile = decoded
                    .inner
                    .to_rvz(
                        progress_bar,
                        &tmp_directory.path(),
                        compression_algorithm,
                        compression_level,
                        block_size,
                    )
                    .await?;
                check_and_persist(
                    connection,
                    progress_bar,
                    &[rom],
                    &decoded.source,
                    &new_rvz_romfile,
                    romfile.id,
                    check,
                    header,
                    diff,
                    true,
                )
                .await?;
            }
        }
    }

    Ok(())
}

async fn to_original(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: HashMap<i64, Romfile>,
    check: bool,
    header: &Option<Header>,
) -> Result<()> {
    // partition archives
    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    // partition CHDs
    let (mut chds, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);
    // make sure children are converted before parents
    let lineage = ChdLineage::load(connection, &chds, &romfiles_by_id).await?;
    lineage.sort(&mut chds);

    // partition CSOs
    let (csos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[CSO_EXTENSION]);

    // partition NSZs
    let (nszs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[NSZ_EXTENSION]);

    // partition OREs
    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);
    let ores = by_ore(ores, &romfiles_by_id);

    // partition RVZs
    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    // partition WUXs and WUAs
    let (wuxs, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[WUX_EXTENSION, WUA_EXTENSION]);

    // partition ZSOs
    let (zsos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ZSO_EXTENSION]);

    // drop originals
    drop(others);

    // convert archives
    let mut shared_archive_ids: HashSet<i64> = HashSet::new();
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
        let archive = romfile.as_common(connection).await?;
        let archive_romfiles = match archive.as_archive(progress_bar, None).await {
            Ok(archive_romfiles) => archive_romfiles,
            Err(error) if is_not_found(&error) && is_gone(progress_bar, &archive.path) => continue,
            Err(error) => return Err(error),
        };
        let is_nus_title = roms.iter().any(|rom| is_tmd_name(&rom.name));
        let roms: Vec<&Rom> = roms
            .iter()
            .filter(|rom| rom.romfile_id.unwrap() == romfile.id)
            .collect();
        let game = find_game_by_id(connection, roms.first().unwrap().game_id).await;
        let Some(archived_roms) = find_archived_roms(
            connection,
            progress_bar,
            &archive.path,
            &archive_romfiles,
            &roms,
            &game,
        )
        .await
        else {
            continue;
        };
        let is_shared = is_shared_archive(
            connection,
            romfile,
            archive_romfiles.len(),
            roms.len(),
            &mut shared_archive_ids,
        )
        .await;
        // an arcade game's or a NUS title's files go in a folder of their own, as do those of
        // games that share an archive, which can have the same names
        let in_folder = system.arcade || is_nus_title || is_shared;

        let destination_directory = match in_folder {
            true => {
                let romfile_path = &archive_romfiles.first().unwrap().romfile.path;
                // the archive may have the name of another game, whose files are in that folder
                romfile_path.parent().unwrap().join(&game.name)
            }
            false => archive_romfiles
                .first()
                .unwrap()
                .romfile
                .path
                .parent()
                .unwrap()
                .to_path_buf(),
        };
        if roms
            .iter()
            .any(|rom| is_taken(progress_bar, &destination_directory.join(&rom.name)))
        {
            continue;
        }
        if in_folder {
            create_directory(progress_bar, &destination_directory, false).await?;
        }

        // a file can come to one of the places after that look: only the files created here
        // are written to, and deleted if the game is not converted
        let mut new_paths: Vec<PathBuf> = vec![];
        let converted: Result<()> = async {
            for rom in &roms {
                let path = destination_directory.join(&rom.name);
                create_directory(progress_bar, &path.parent().unwrap(), true).await?;
                match std::fs::File::create_new(&path) {
                    Ok(_) => new_paths.push(path),
                    // a symlink that leads nowhere included
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        warn_taken(progress_bar, &path);
                        return Ok(());
                    }
                    Err(error) => {
                        return Err(error)
                            .with_context(|| format!("Failed to create \"{}\"", path.display()));
                    }
                }
            }

            let mut common_romfiles: Vec<CommonRomfile> = vec![];
            for (archived_rom, rom) in archived_roms.into_iter().zip(&roms) {
                common_romfiles.push(
                    extract_rom(
                        connection,
                        progress_bar,
                        archived_rom,
                        rom,
                        &destination_directory,
                    )
                    .await?,
                );
            }

            if check {
                for (common_romfile, rom) in common_romfiles.iter().zip(&roms) {
                    if common_romfile
                        .check(connection, progress_bar, header, &[rom])
                        .await
                        .is_err()
                    {
                        print_error(progress_bar, "Integrity check failed, reverting conversion");
                        return Ok(());
                    }
                }
            }

            let Some(mut transaction) =
                begin_storing(connection, progress_bar, &common_romfiles, romfile).await?
            else {
                return Ok(());
            };
            // `sort-roms` moves a file before it stores its new path
            if is_gone(progress_bar, &archive.path) {
                return Ok(());
            }
            // another run that converted the game keeps the archive, its row unchanged, for
            // the games that share it
            let archived = find_roms_by_romfile_id(&mut transaction, romfile.id).await;
            if !roms.iter().all(|rom| {
                archived
                    .iter()
                    .any(|archived_rom| archived_rom.id == rom.id)
            }) {
                print_skip(
                    progress_bar,
                    &format!("\"{}\" converted meanwhile, skipping", game.name),
                );
                return Ok(());
            }
            for (common_romfile, rom) in common_romfiles.iter().zip(&roms) {
                let romfile_id = common_romfile
                    .create(
                        &mut transaction,
                        progress_bar,
                        RomfileType::Romfile,
                        Some(system.id),
                    )
                    .await?;
                update_rom_romfile(&mut transaction, rom.id, Some(romfile_id)).await;
            }

            // the ROMs that are not converted, such as another game's, are only in the archive
            let leftovers = if archived.len() == roms.len() {
                delete_romfile_by_id(&mut transaction, romfile.id).await;
                Leftovers::of(&[&archive])
            } else {
                print_info(
                    progress_bar,
                    &format!("\"{archive}\" still holds ROMs that were not converted, keeping it"),
                );
                Leftovers::default()
            };
            // it commits before anything in it can fail: the files are the library's then
            new_paths.clear();
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await
        }
        .await;
        delete_unstored(connection, progress_bar, &new_paths).await;
        match converted {
            // `sort-roms` moved the archive, or another run converted the game
            Err(error) if is_not_found(&error) && is_gone(progress_bar, &archive.path) => {}
            converted => converted?,
        }
    }

    // convert CHDs
    for roms in chds.values() {
        // leave arcade CHDs untouched
        if roms.iter().any(|rom| rom.disk) {
            continue;
        }
        let Some(game_roms) =
            or_skip_game(progress_bar, partition_chd_game_roms(roms, &romfiles_by_id))
        else {
            continue;
        };
        let gdi_rom = game_roms.gdi_rom();
        let ChdGameRoms {
            chd_romfile: romfile,
            cue_rom,
            chd_roms: bin_roms,
            extra_roms,
        } = game_roms;
        if !find_romfiles_by_parent_id(connection, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let chd_romfile = romfile_as_chd(connection, romfile).await?;
        match chd_romfile.chd_type {
            ChdType::Cd => {
                if let Some(gdi_rom) = gdi_rom {
                    gdi_chd_to_original(
                        connection,
                        progress_bar,
                        system,
                        header,
                        romfile,
                        &chd_romfile,
                        &bin_roms,
                        gdi_rom,
                        &romfiles_by_id,
                    )
                    .await?;
                    continue;
                }
                let Some(cue_rom) = cue_rom_or_skip(progress_bar, cue_rom, romfile) else {
                    continue;
                };
                // the tracks go to the linked ROMs in order, so a count that differs would give
                // some another's name, leave some to no ROM, or leave a ROM without a file
                if chd_romfile.track_count != bin_roms.len() {
                    print_warning(
                        progress_bar,
                        &format!(
                            "\"{}\" holds {} tracks for {} ROMs, skipping",
                            romfile.path,
                            chd_romfile.track_count,
                            bin_roms.len()
                        ),
                    );
                    continue;
                }
                // a single track keeps the CHD's name. Several have it with their number until
                // they get their ROMs', and a ROM beside the CHD can have such a name
                let directory = chd_romfile.romfile.path.parent().unwrap();
                let track_paths = chd_romfile.extracted_track_paths(directory);
                if (chd_romfile.track_count == 1 || !extra_roms.is_empty())
                    && track_paths.iter().any(|path| is_taken(progress_bar, path))
                {
                    continue;
                }
                // the tracks get their ROMs' names in turn, which must not replace a later one
                if let Some((_, rom)) = bin_roms.iter().enumerate().find(|(index, rom)| {
                    let path = directory.join(&rom.name);
                    track_paths
                        .iter()
                        .skip(index + 1)
                        .any(|other| *other == path)
                }) {
                    print_warning(
                        progress_bar,
                        &format!(
                            "\"{}\" is the name another track of \"{}\" is first extracted under, skipping",
                            rom.name, romfile.path
                        ),
                    );
                    continue;
                }
                let cue_romfile = romfiles_by_id
                    .get(&cue_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(connection)
                    .await?;
                let cue_bin_romfile = chd_romfile
                    .to_cue_bin(
                        progress_bar,
                        &chd_romfile.romfile.path.parent().unwrap(),
                        Some(cue_romfile),
                        &bin_roms,
                        false,
                    )
                    .await?;

                if check {
                    let mut error = false;
                    for (bin_romfile, bin_rom) in cue_bin_romfile
                        .bin_romfiles
                        .iter()
                        .zip(&bin_roms)
                        .collect::<Vec<(&CommonRomfile, &&Rom)>>()
                    {
                        if bin_romfile
                            .check(connection, progress_bar, header, &[bin_rom])
                            .await
                            .is_err()
                        {
                            error = true;
                            break;
                        };
                    }
                    if error {
                        print_error(progress_bar, "Integrity check failed, reverting conversion");
                        for bin_romfile in cue_bin_romfile.bin_romfiles {
                            bin_romfile.delete(progress_bar, false).await?;
                        }
                        continue;
                    }
                }

                // several tracks replace what is at their ROMs' names, now and on the next run:
                // only a single one is known to be a new file
                let new_files = if chd_romfile.track_count == 1 {
                    cue_bin_romfile.bin_romfiles.as_slice()
                } else {
                    &[]
                };
                let stored = async {
                    let Some(mut transaction) =
                        begin_storing(connection, progress_bar, new_files, romfile).await?
                    else {
                        return Ok(());
                    };
                    for (bin_romfile, bin_rom) in cue_bin_romfile
                        .bin_romfiles
                        .iter()
                        .zip(&bin_roms)
                        .collect::<Vec<(&CommonRomfile, &&Rom)>>()
                    {
                        let romfile_id = bin_romfile
                            .create(
                                &mut transaction,
                                progress_bar,
                                RomfileType::Romfile,
                                Some(system.id),
                            )
                            .await?;
                        update_rom_romfile(&mut transaction, bin_rom.id, Some(romfile_id)).await;
                    }
                    delete_romfile_by_id(&mut transaction, romfile.id).await;
                    Leftovers::of(&[&chd_romfile.romfile])
                        .commit_then_delete(transaction, progress_bar)
                        .await
                }
                .await;
                or_delete(connection, progress_bar, new_files, romfile, stored).await?;
            }
            ChdType::Dvd | ChdType::Hd | ChdType::Ld => {
                // extracted under the CHD's name
                let extension = match chd_romfile.chd_type {
                    ChdType::Dvd => ISO_EXTENSION,
                    ChdType::Hd => RDSK_EXTENSION,
                    ChdType::Ld => RIFF_EXTENSION,
                    ChdType::Cd => unreachable!(),
                };
                let extracted_path = chd_romfile.romfile.path.with_extension(extension);
                if is_taken(progress_bar, &extracted_path) {
                    continue;
                }
                let extracted = match chd_romfile.chd_type {
                    ChdType::Dvd => {
                        chd_romfile
                            .to_iso(progress_bar, &chd_romfile.romfile.path.parent().unwrap())
                            .await?
                            .romfile
                    }
                    ChdType::Hd => {
                        chd_romfile
                            .to_rdsk(progress_bar, &chd_romfile.romfile.path.parent().unwrap())
                            .await?
                            .romfile
                    }
                    ChdType::Ld => {
                        chd_romfile
                            .to_riff(progress_bar, &chd_romfile.romfile.path.parent().unwrap())
                            .await?
                            .romfile
                    }
                    ChdType::Cd => unreachable!(),
                };
                if check
                    && !passes_check(connection, progress_bar, header, &bin_roms, &extracted)
                        .await?
                {
                    continue;
                }
                let new_files = std::slice::from_ref(&extracted);
                let stored = async {
                    let Some(mut transaction) =
                        begin_storing(connection, progress_bar, new_files, romfile).await?
                    else {
                        return Ok(());
                    };
                    extracted
                        .update(&mut transaction, progress_bar, romfile.id)
                        .await?;
                    update_romfile_parent(&mut transaction, romfile.id, None).await;
                    Leftovers::of(&[&chd_romfile.romfile])
                        .commit_then_delete(transaction, progress_bar)
                        .await
                }
                .await;
                or_delete(connection, progress_bar, new_files, romfile, stored).await?;
            }
        }
    }

    // convert CSOs/ZSOs
    for roms in csos.values().chain(zsos.values()) {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let xso_romfile = romfile.as_common(connection).await?.as_xso().await?;
        let iso_romfile = xso_romfile
            .to_iso(progress_bar, &xso_romfile.romfile.path.parent().unwrap())
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &xso_romfile.romfile,
            &iso_romfile.romfile,
            romfile.id,
            check,
            header,
            false,
            false,
        )
        .await?;
    }

    // convert NSZs
    for roms in nszs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let nsz_romfile = romfile.as_common(connection).await?.as_nsz()?;
        let nsp_romfile = nsz_romfile
            .to_nsp(progress_bar, &nsz_romfile.romfile.path.parent().unwrap())
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &nsz_romfile.romfile,
            &nsp_romfile.romfile,
            romfile.id,
            check,
            header,
            false,
            false,
        )
        .await?;
    }

    // convert OREs
    for roms in ores.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let ore_romfile = romfile.as_common(connection).await?.as_ore()?;
        let directory = ore_romfile.romfile.path.parent().unwrap();
        if ore_romfile.is_folder()? {
            // a Wii U title's NUS folder, or a set's ROMs, in a folder named
            // after its ORE, a romfile a file, a title's ticket beside them
            let folder = directory.join(ore_romfile.romfile.path.file_stem().unwrap());
            let roms: Vec<&Rom> = roms.iter().collect();
            let files = ore_romfile.to_files(progress_bar, &folder, &roms).await?;
            let mut error = false;
            if check {
                for (file, rom) in files.iter().zip(&roms) {
                    if file
                        .check(connection, progress_bar, header, &[rom])
                        .await
                        .is_err()
                    {
                        error = true;
                        break;
                    }
                }
            }
            if error {
                print_error(progress_bar, "Integrity check failed, reverting conversion");
                remove_directory(progress_bar, &folder, false).await?;
                continue;
            }
            let mut transaction = begin_immediate_transaction(connection).await;
            for (file, rom) in files.iter().zip(&roms) {
                let romfile_id = file
                    .create(
                        &mut transaction,
                        progress_bar,
                        RomfileType::Romfile,
                        Some(system.id),
                    )
                    .await?;
                update_rom_romfile(&mut transaction, rom.id, Some(romfile_id)).await;
            }
            delete_romfile_by_id(&mut transaction, romfile.id).await;
            Leftovers::of(&[&ore_romfile.romfile])
                .commit_then_delete(transaction, progress_bar)
                .await?;
            continue;
        }
        if !ore_romfile.is_cd()? {
            // a cartridge's ROM under its name, a package as the CDN
            // served it, a disc image as an ISO
            let original = if ore_romfile.is_rom()? || ore_romfile.is_package()? {
                ore_romfile
                    .to_rom(progress_bar, &directory, &rom.name)
                    .await?
            } else {
                ore_romfile.to_iso(progress_bar, &directory).await?.romfile
            };
            // a game card's dump holding its ROM, an image, behind a header
            // is checked by the image
            match original.clone().as_psv() {
                Ok(psv_romfile) => {
                    check_and_persist(
                        connection,
                        progress_bar,
                        &[rom],
                        &ore_romfile.romfile,
                        &psv_romfile,
                        romfile.id,
                        check,
                        header,
                        false,
                        false,
                    )
                    .await?;
                }
                Err(_) => {
                    check_and_persist(
                        connection,
                        progress_bar,
                        &[rom],
                        &ore_romfile.romfile,
                        &original,
                        romfile.id,
                        check,
                        header,
                        false,
                        false,
                    )
                    .await?;
                }
            }
            continue;
        }

        // a CD's cue sheet and tracks, a romfile each
        let cue_name = roms
            .iter()
            .find(|rom| rom.name.ends_with(CUE_EXTENSION))
            .map(|rom| rom.name.as_str());
        let cue_bin_romfile = ore_romfile
            .to_cue_bin_files(progress_bar, &directory, cue_name)
            .await?;
        // a cue sheet unlike the DAT's, which no ROM points to, goes
        if cue_name.is_none() {
            cue_bin_romfile
                .cue_romfile
                .delete(progress_bar, false)
                .await?;
        }
        let files = files_for_roms(cue_bin_romfile, roms)?;
        if check {
            let mut error = false;
            for (file, rom) in &files {
                if file
                    .check(connection, progress_bar, header, &[rom])
                    .await
                    .is_err()
                {
                    error = true;
                    break;
                }
            }
            if error {
                print_error(progress_bar, "Integrity check failed, reverting conversion");
                for (file, _) in &files {
                    file.delete(progress_bar, false).await?;
                }
                continue;
            }
        }
        let mut transaction = begin_immediate_transaction(connection).await;
        for (file, rom) in &files {
            let romfile_id = file
                .create(
                    &mut transaction,
                    progress_bar,
                    RomfileType::Romfile,
                    Some(system.id),
                )
                .await?;
            update_rom_romfile(&mut transaction, rom.id, Some(romfile_id)).await;
        }
        delete_romfile_by_id(&mut transaction, romfile.id).await;

        Leftovers::of(&[&ore_romfile.romfile])
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert RVZs
    for roms in rvzs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let rvz_romfile = romfile.as_common(connection).await?.as_rvz()?;
        let iso_romfile = rvz_romfile
            .to_iso(progress_bar, &rvz_romfile.romfile.path.parent().unwrap())
            .await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &rvz_romfile.romfile,
            &iso_romfile.romfile,
            romfile.id,
            check,
            header,
            false,
            false,
        )
        .await?;
    }

    // convert WUXs and WUAs, to the WUD named as the DAT names it
    for roms in wuxs.values() {
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(connection).await?;
        let path = source.path.parent().unwrap().join(&rom.name);
        let wud_romfile = disc_to_wud(progress_bar, source.clone(), &path).await?;
        check_and_persist(
            connection,
            progress_bar,
            &[rom],
            &source,
            &wud_romfile.romfile,
            romfile.id,
            check,
            header,
            false,
            false,
        )
        .await?;
    }

    Ok(())
}

/// Extracts the tracks of a GDI set's CHD beside its loose sheet. They are checked
/// whatever `--no-check` says: their hashes alone tell which way of cutting the disc
/// is the set's, and the CHD, which goes, is the only one to have them.
#[allow(clippy::too_many_arguments)]
async fn gdi_chd_to_original(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    header: &Option<Header>,
    romfile: &Romfile,
    chd_romfile: &ChdRomfile,
    track_roms: &[&Rom],
    gdi_rom: &Rom,
    romfiles_by_id: &HashMap<i64, Romfile>,
) -> Result<()> {
    let gdi_romfile = &romfiles_by_id[&gdi_rom.romfile_id.unwrap()];
    if is_in_trash(gdi_romfile) && !is_in_trash(romfile) {
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" is in the trash but not \"{}\", skipping",
                gdi_romfile.path, romfile.path
            ),
        );
        return Ok(());
    }
    let gdi_path = gdi_romfile.as_common(connection).await?.path;
    let directory = gdi_path.parent().unwrap();
    if track_roms
        .iter()
        .any(|rom| is_taken(progress_bar, &directory.join(&rom.name)))
    {
        return Ok(());
    }
    let extracted = chd_romfile
        .extract_gdi_tracks(connection, progress_bar, header, track_roms, gdi_rom)
        .await
        .with_context(|| format!("Failed to extract the GDI tracks of \"{}\"", romfile.path));
    let Some((_tmp_directory, tracks)) = or_skip_game(progress_bar, extracted) else {
        return Ok(());
    };

    let files: Vec<(&PathBuf, PathBuf)> = tracks
        .iter()
        .map(|(rom, track_romfile)| (&track_romfile.path, directory.join(&rom.name)))
        .collect();
    let staged_files = stage_files(progress_bar, &files).await?;
    let roms: Vec<Vec<&Rom>> = tracks.iter().map(|(rom, _)| vec![*rom]).collect();
    store_gdi_set(
        connection,
        progress_bar,
        system.id,
        staged_files,
        &roms,
        None,
        // the tracks go beside the sheet
        &[("File", romfile), ("GDI sheet", gdi_romfile)],
        romfiles_by_id,
    )
    .await
}

async fn print_diff(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[&Rom],
    old_romfiles: &[&CommonRomfile],
    new_romfiles: &[&CommonRomfile],
) -> Result<()> {
    let original_size = roms.par_iter().map(|&r| r.size as u64).sum();
    let mut old_size = 0u64;
    for &romfile in old_romfiles {
        old_size += romfile.get_size(connection, progress_bar).await?;
    }
    let mut new_size = 0u64;
    for &romfile in new_romfiles {
        new_size += romfile.get_size(connection, progress_bar).await?;
    }
    print_info(
        progress_bar,
        &format!(
            "Before: {} ({:.1}%); After: {} ({:.1}%); Original: {}",
            HumanBytes(old_size),
            old_size as f64 / original_size as f64 * 100f64,
            HumanBytes(new_size),
            new_size as f64 / original_size as f64 * 100f64,
            HumanBytes(original_size)
        ),
    );
    Ok(())
}

#[cfg(test)]
mod tests;
