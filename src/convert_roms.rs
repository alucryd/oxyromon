use super::archive;
use super::archive::{ArchiveCompression, ArchiveFile, ArchiveRomfile, AsArchive, ToArchive};
use super::chd::{AsRdsk, AsRiff, ChdType, ToChd, ToRdsk, ToRiff};
use super::common::*;
use super::config::*;
use super::database::*;
use super::generate_playlists::DISC_REGEX;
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
use super::wux::{AsWua, AsWud, ToWux, disc_to_wud, has_extension, is_tmd_name, stored_ticket};
use super::xso::{AsXso, ToXso, XsoType};
use anyhow::{Context, Result, bail};
use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indexmap::map::IndexMap;
use indicatif::{HumanBytes, ProgressBar};
use rayon::prelude::*;
use sqlx::Transaction;
use sqlx::sqlite::{Sqlite, SqliteConnection};
use std::collections::HashMap;
use std::mem::drop;
use std::path::{Path, PathBuf};
use std::str::FromStr;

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

    let (roms_by_game_id, games_by_id, romfiles_by_id) =
        load_rom_data(connection, games, true).await;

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
        Some(system_names) => resolve_systems_by_name_like(connection, system_names).await,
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
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let game = games_by_id.get(&bin_roms.first().unwrap().game_id).unwrap();
        let romfile = romfiles_by_id
            .get(&bin_roms.first().unwrap().romfile_id.unwrap())
            .unwrap();
        if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let chd_romfile = romfile_as_chd(&mut transaction, romfile).await?;
        let leftovers = match chd_romfile.chd_type {
            ChdType::Cd => {
                let cue_rom = cue_roms.first().unwrap();
                let cue_romfile = romfiles_by_id
                    .get(&cue_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(&mut transaction)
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
                    let roms = [cue_roms.as_slice(), bin_roms.as_slice()].concat();
                    for (archive_romfile, rom) in archive_romfiles.iter().zip(roms) {
                        if archive_romfile
                            .check(&mut transaction, progress_bar, header, &[rom])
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

                archive_romfiles
                    .first()
                    .unwrap()
                    .romfile
                    .update(&mut transaction, progress_bar, romfile.id)
                    .await?;
                update_romfile_parent(&mut transaction, romfile.id, None).await;
                update_rom_romfile(&mut transaction, cue_rom.id, Some(romfile.id)).await;
                delete_romfile_by_id(&mut transaction, cue_rom.romfile_id.unwrap()).await;

                if diff {
                    print_diff(
                        &mut transaction,
                        progress_bar,
                        &roms.iter().collect::<Vec<&Rom>>(),
                        &[&cue_bin_romfile.cue_romfile, &chd_romfile.romfile],
                        &[&archive_romfiles.first().unwrap().romfile],
                    )
                    .await?;
                }

                Leftovers::of(&[&cue_bin_romfile.cue_romfile, &chd_romfile.romfile])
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
                let archive_romfile = extracted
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

                let diff_roms = roms.iter().collect::<Vec<&Rom>>();
                let old_romfiles = [&chd_romfile.romfile];
                let Some(leftovers) = finish_conversion(
                    &mut transaction,
                    progress_bar,
                    &archive_romfile,
                    romfile.id,
                    check.then(|| (header, std::slice::from_ref(bin_roms.first().unwrap()))),
                    diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
                    &[&chd_romfile.romfile],
                    false,
                )
                .await?
                else {
                    continue;
                };
                update_romfile_parent(&mut transaction, romfile.id, None).await;
                leftovers
            }
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert CSOs
    for roms in csos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let cso_romfile = romfile.as_common(&mut transaction).await?.as_xso().await?;
        let archive_romfile = cso_romfile
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                &cso_romfile.romfile.path.parent().unwrap(),
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;

        let check_roms = [rom];
        let diff_roms = roms.iter().collect::<Vec<&Rom>>();
        let old_romfiles = [&cso_romfile.romfile];
        let Some(leftovers) = finish_conversion(
            &mut transaction,
            progress_bar,
            &archive_romfile,
            romfile.id,
            check.then_some((header, check_roms.as_slice())),
            diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
            &[&cso_romfile.romfile],
            false,
        )
        .await?
        else {
            continue;
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert NSZs
    for roms in nszs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let nsz_romfile = romfile.as_common(&mut transaction).await?.as_nsz()?;
        let archive_romfile = nsz_romfile
            .to_nsp(progress_bar, &tmp_directory.path())
            .await?
            .romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                &nsz_romfile.romfile.path.parent().unwrap(),
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;

        let check_roms = [rom];
        let diff_roms = roms.iter().collect::<Vec<&Rom>>();
        let old_romfiles = [&nsz_romfile.romfile];
        let Some(leftovers) = finish_conversion(
            &mut transaction,
            progress_bar,
            &archive_romfile,
            romfile.id,
            check.then_some((header, check_roms.as_slice())),
            diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
            &[&nsz_romfile.romfile],
            false,
        )
        .await?
        else {
            continue;
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert WUXs and WUAs
    for roms in wuxs.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(&mut transaction).await?;
        let archive_romfile = disc_to_wud(
            progress_bar,
            source.clone(),
            &tmp_directory.path().join(&rom.name),
        )
        .await?
        .romfile
        .to_archive(
            progress_bar,
            &tmp_directory.path(),
            &source.path.parent().unwrap(),
            &game.name,
            &archive_type,
            compression,
            solid,
        )
        .await?;

        let check_roms = [rom];
        let diff_roms = roms.iter().collect::<Vec<&Rom>>();
        let old_romfiles = [&source];
        let Some(leftovers) = finish_conversion(
            &mut transaction,
            progress_bar,
            &archive_romfile,
            romfile.id,
            check.then_some((header, check_roms.as_slice())),
            diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
            &[&source],
            false,
        )
        .await?
        else {
            continue;
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert OREs
    for roms in ores.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let ore_romfile = romfile.as_common(&mut transaction).await?.as_ore()?;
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
                    others.push((id, other.as_common(&mut transaction).await?.as_ore()?));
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
                    .check(&mut transaction, progress_bar, header, &[rom])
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
        archive_romfile
            .update(&mut transaction, progress_bar, romfile.id)
            .await?;

        if diff {
            let mut sources = vec![&ore_romfile.romfile];
            sources.extend(others.iter().map(|(_, other)| &other.romfile));
            print_diff(
                &mut transaction,
                progress_bar,
                &roms.iter().collect::<Vec<&Rom>>(),
                &sources,
                &[archive_romfile],
            )
            .await?;
        }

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
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let rvz_romfile = romfile.as_common(&mut transaction).await?.as_rvz()?;
        let archive_romfile = rvz_romfile
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                &rvz_romfile.romfile.path.parent().unwrap(),
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;

        let check_roms = [rom];
        let diff_roms = roms.iter().collect::<Vec<&Rom>>();
        let old_romfiles = [&rvz_romfile.romfile];
        let Some(leftovers) = finish_conversion(
            &mut transaction,
            progress_bar,
            &archive_romfile,
            romfile.id,
            check.then_some((header, check_roms.as_slice())),
            diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
            &[&rvz_romfile.romfile],
            false,
        )
        .await?
        else {
            continue;
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert ZSOs
    for roms in zsos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let zso_romfile = romfile.as_common(&mut transaction).await?.as_xso().await?;
        let archive_romfile = zso_romfile
            .to_iso(progress_bar, &tmp_directory.path())
            .await?
            .romfile
            .to_archive(
                progress_bar,
                &tmp_directory.path(),
                &zso_romfile.romfile.path.parent().unwrap(),
                &game.name,
                &archive_type,
                compression,
                solid,
            )
            .await?;

        let check_roms = [rom];
        let diff_roms = roms.iter().collect::<Vec<&Rom>>();
        let old_romfiles = [&zso_romfile.romfile];
        let Some(leftovers) = finish_conversion(
            &mut transaction,
            progress_bar,
            &archive_romfile,
            romfile.id,
            check.then_some((header, check_roms.as_slice())),
            diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
            &[&zso_romfile.romfile],
            false,
        )
        .await?
        else {
            continue;
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert archives
    for roms in archives.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let romfile = romfiles_by_id
            .get(&roms.first().unwrap().romfile_id.unwrap())
            .unwrap();
        let archive_romfiles = romfile
            .as_common(&mut transaction)
            .await?
            .as_archive(progress_bar, None)
            .await?;
        let source_archive_type = archive_romfiles.first().unwrap().archive_type;
        let mut archive_romfiles_roms: Vec<(ArchiveRomfile, &Rom)> = vec![];
        for rom in roms {
            let archive_romfile = archive_romfiles
                .iter()
                .find(|archive_romfile| archive_romfile.path == rom.name)
                .unwrap();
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
            } else if recompress {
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
                        .check(&mut transaction, progress_bar, header, &[rom])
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

            let source = romfile.as_common(&mut transaction).await?;
            let leftovers = if source_archive_type != archive_type {
                archive_romfile_rom
                    .0
                    .romfile
                    .update(&mut transaction, progress_bar, romfile.id)
                    .await?;
                Leftovers::of(&[&source])
            } else {
                // the rename replaces the source in one step
                archive_romfile_rom
                    .0
                    .romfile
                    .rename(
                        progress_bar,
                        &romfile.as_common(&mut transaction).await?.path,
                        false,
                    )
                    .await?
                    .update(&mut transaction, progress_bar, romfile.id)
                    .await?;
                Leftovers::default()
            };
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        } else {
            commit_transaction(transaction).await;
        }
    }

    // convert others
    for (game_id, mut roms) in roms_by_game_id {
        let mut transaction = begin_transaction(connection).await;
        let leftovers = if roms.len() == 1 && !system.arcade {
            let rom = roms.first().unwrap();
            let game = games_by_id.get(&rom.game_id).unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let common_romfile = romfile.as_common(&mut transaction).await?;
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

            let check_roms = [rom];
            let diff_roms = roms.iter().collect::<Vec<&Rom>>();
            let old_romfiles = [&common_romfile];
            let Some(leftovers) = finish_conversion(
                &mut transaction,
                progress_bar,
                &archive_romfile,
                romfile.id,
                check.then_some((header, check_roms.as_slice())),
                diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
                &[&common_romfile],
                false,
            )
            .await?
            else {
                continue;
            };
            leftovers
        } else {
            let game = games_by_id.get(&game_id).unwrap();
            roms.retain(|rom| {
                let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
                !(romfile.path.ends_with(match archive_type {
                    archive::ArchiveType::Sevenzip => SEVENZIP_EXTENSION,
                    archive::ArchiveType::Zip => ZIP_EXTENSION,
                }))
            });
            let directory = romfiles_by_id
                .get(&roms.first().unwrap().romfile_id.unwrap())
                .unwrap()
                .as_common(&mut transaction)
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
            let mut archive_romfiles: Vec<ArchiveRomfile> = vec![];
            for romfile in &romfiles {
                let common_romfile = romfile.as_common(&mut transaction).await?;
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
                        .check(&mut transaction, progress_bar, header, &[rom])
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

            if diff {
                let mut common_romfiles: Vec<CommonRomfile> = vec![];
                for romfile in romfiles {
                    common_romfiles.push(romfile.as_common(&mut transaction).await?)
                }
                print_diff(
                    &mut transaction,
                    progress_bar,
                    &roms.iter().collect::<Vec<&Rom>>(),
                    &common_romfiles.iter().collect::<Vec<&CommonRomfile>>(),
                    &[archive_romfile],
                )
                .await?;
            }

            for rom in &roms {
                delete_romfile_by_id(&mut transaction, rom.romfile_id.unwrap()).await;
                update_rom_romfile(&mut transaction, rom.id, Some(archive_romfile_id)).await;
            }
            if system.arcade {
                Leftovers {
                    tree: Some(directory),
                    ..Default::default()
                }
            } else {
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
                    // a NUS title's folder only once empty: it is not ours alone
                    folder: nus_title.then_some(directory),
                    tree: None,
                }
            }
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    Ok(())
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

    // convert archives
    for roms in archives.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let mut romfiles: Vec<&Romfile> = roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();

        if romfiles.len() > 1 {
            bail!("Multiple archives found");
        }

        let romfile = romfiles.first().unwrap();
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(&mut transaction, game, parents, prompt_for_parents).await?;

        let leftovers = if roms.len() == 1 {
            let rom = roms.first().unwrap();
            let archive_romfile = romfile
                .as_common(&mut transaction)
                .await?
                .as_archive(progress_bar, Some(rom))
                .await?
                .pop()
                .unwrap();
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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                _ => {
                    print_skip(progress_bar, "Unsupported file type, skipping");
                    continue;
                }
            };
            let source = romfile.as_common(&mut transaction).await?;
            let check_roms = [rom];
            let diff_roms = roms.iter().collect::<Vec<&Rom>>();
            let old_romfiles = [&source];
            let Some(leftovers) = finish_conversion(
                &mut transaction,
                progress_bar,
                &chd_romfile,
                romfile.id,
                check.then_some((header, check_roms.as_slice())),
                diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
                &[&source],
                false,
            )
            .await?
            else {
                continue;
            };
            update_romfile_parent(
                &mut transaction,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            )
            .await;
            leftovers
        } else {
            let (mut cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
                .iter()
                .partition(|rom| rom.name.ends_with(CUE_EXTENSION));

            if cue_roms.is_empty() {
                print_skip(progress_bar, "No CUE file, skipping");
                continue;
            }

            let cue_rom = cue_roms.pop().unwrap();
            let decoded = archive_to_cue_bin(
                &mut transaction,
                progress_bar,
                cue_rom,
                &bin_roms,
                romfile,
                &tmp_directory,
            )
            .await?;
            let cue_bin_romfile = decoded.inner;
            let chd_romfile = cue_bin_romfile
                .to_chd(
                    progress_bar,
                    &decoded.source.path.parent().unwrap(),
                    cd_compression_algorithms,
                    cd_hunk_size,
                    parent_as_common(&mut transaction, &parent_chd_romfile).await?,
                )
                .await?;
            if check
                && chd_romfile
                    .check(&mut transaction, progress_bar, header, &bin_roms)
                    .await
                    .is_err()
            {
                print_error(progress_bar, "Integrity check failed, reverting conversion");
                chd_romfile.romfile.delete(progress_bar, false).await?;
                continue;
            };
            if diff {
                print_diff(
                    &mut transaction,
                    progress_bar,
                    &roms.iter().collect::<Vec<&Rom>>(),
                    &[&decoded.source],
                    &[&cue_bin_romfile.cue_romfile, &chd_romfile.romfile],
                )
                .await?;
            }
            let cue_romfile_id = cue_bin_romfile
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
                .await?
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
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert CUE/BIN
    for roms in cue_bins.values() {
        let mut transaction = begin_transaction(connection).await;
        let game = games_by_id.get(&roms.first().unwrap().game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(&mut transaction, game, parents, prompt_for_parents).await?;
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let cue_bin_romfile = assemble_cue_bin(
            &mut transaction,
            &romfiles_by_id,
            cue_roms.first().unwrap(),
            &bin_roms,
        )
        .await?;
        let chd_romfile = cue_bin_romfile
            .to_chd(
                progress_bar,
                &cue_bin_romfile.cue_romfile.path.parent().unwrap(),
                cd_compression_algorithms,
                cd_hunk_size,
                parent_as_common(&mut transaction, &parent_chd_romfile).await?,
            )
            .await?;

        if check
            && chd_romfile
                .check(&mut transaction, progress_bar, header, &bin_roms)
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
                &mut transaction,
                progress_bar,
                &roms,
                &romfiles.iter().collect::<Vec<&CommonRomfile>>(),
                &[&chd_romfile.romfile],
            )
            .await?;
        }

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

    // convert ISOs
    for roms in isos.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(&mut transaction, game, parents, prompt_for_parents).await?;
        let decoded = common_as_source(&mut transaction, romfile).await?;
        let chd_romfile = decoded
            .inner
            .as_iso()?
            .to_chd(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                dvd_compression_algorithms,
                dvd_hunk_size,
                parent_as_common(&mut transaction, &parent_chd_romfile).await?,
            )
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &[rom],
            &decoded.source,
            &chd_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            update_romfile_parent(
                &mut transaction,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            )
            .await;
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert CSOs/ZSOs
    for roms in csos.values().chain(zsos.values()) {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(&mut transaction, game, parents, prompt_for_parents).await?;
        let decoded = xso_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
        let chd_romfile = decoded
            .inner
            .to_chd(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                dvd_compression_algorithms,
                dvd_hunk_size,
                parent_as_common(&mut transaction, &parent_chd_romfile).await?,
            )
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &[rom],
            &decoded.source,
            &chd_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            update_romfile_parent(
                &mut transaction,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            )
            .await;
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert RDSKs/RIFFs
    for roms in others.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let game = games_by_id.get(&rom.game_id).unwrap();
        let parent_chd_romfile =
            find_parent_chd(&mut transaction, game, parents, prompt_for_parents).await?;
        let mimetype = get_mimetype(&romfile.as_common(&mut transaction).await?.path).await?;
        if let Some(mimetype) = mimetype {
            let chd_romfile = match mimetype.extension() {
                RDSK_EXTENSION => {
                    let rdsk_romfile = romfile.as_common(&mut transaction).await?.as_rdsk().await?;
                    rdsk_romfile
                        .to_chd(
                            progress_bar,
                            &rdsk_romfile.romfile.path.parent().unwrap(),
                            hd_compression_algorithms,
                            hd_hunk_size,
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                RIFF_EXTENSION => {
                    let riff_romfile = romfile.as_common(&mut transaction).await?.as_riff().await?;
                    riff_romfile
                        .to_chd(
                            progress_bar,
                            &riff_romfile.romfile.path.parent().unwrap(),
                            ld_compression_algorithms,
                            ld_hunk_size,
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
                        )
                        .await?
                }
                _ => {
                    print_skip(progress_bar, "Unsupported file type, skipping");
                    continue;
                }
            };
            let source = romfile.as_common(&mut transaction).await?;
            let check_roms = [rom];
            let old_romfiles = [&source];
            let Some(leftovers) = finish_conversion(
                &mut transaction,
                progress_bar,
                &chd_romfile,
                romfile.id,
                check.then_some((header, check_roms.as_slice())),
                diff.then_some((check_roms.as_slice(), old_romfiles.as_slice())),
                &[&source],
                false,
            )
            .await?
            else {
                continue;
            };
            update_romfile_parent(
                &mut transaction,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            )
            .await;
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        } else {
            commit_transaction(transaction).await;
        }
    }
    // convert CHDs
    if recompress {
        for roms in chds.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let mut transaction = begin_transaction(connection).await;
            let bin_roms: Vec<&Rom> = roms
                .iter()
                .filter(|rom| !rom.name.ends_with(CUE_EXTENSION))
                .collect();
            let game = games_by_id.get(&bin_roms.first().unwrap().game_id).unwrap();
            let parent_chd_romfile =
                find_parent_chd(&mut transaction, game, parents, prompt_for_parents).await?;
            let mut romfiles: Vec<&Romfile> = bin_roms
                .iter()
                .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
                .collect();
            romfiles.dedup();

            if romfiles.len() > 1 {
                bail!("Multiple CHDs found");
            }

            let romfile = romfiles.first().unwrap();
            if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
                .await
                .is_empty()
                || lineage.has_children(romfile.id)
            {
                print_skip(progress_bar, "CHD has children, skipping");
                continue;
            }

            let chd_romfile = romfile_as_chd(&mut transaction, romfile).await?;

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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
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
                            parent_as_common(&mut transaction, &parent_chd_romfile).await?,
                        )
                        .await?
                }
            };

            let check_roms = [roms.first().unwrap()];
            let diff_roms = roms.iter().collect::<Vec<&Rom>>();
            let old_romfiles = [&chd_romfile.romfile];
            let Some(leftovers) = finish_conversion(
                &mut transaction,
                progress_bar,
                &new_chd_romfile,
                romfile.id,
                check.then_some((header, check_roms.as_slice())),
                diff.then_some((diff_roms.as_slice(), old_romfiles.as_slice())),
                &[&chd_romfile.romfile],
                true,
            )
            .await?
            else {
                continue;
            };
            update_romfile_parent(
                &mut transaction,
                romfile.id,
                parent_chd_romfile.as_ref().map(|romfile| romfile.id),
            )
            .await;

            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    Ok(())
}

/// Finds or prompts for the parent CHD romfile of a game, honoring the
/// parents/prompt flags.
async fn find_parent_chd(
    transaction: &mut SqliteConnection,
    game: &Game,
    parents: bool,
    prompt_for_parents: bool,
) -> Result<Option<Romfile>> {
    if prompt_for_parents {
        prompt_for_parent_romfile(transaction, game, CHD_EXTENSION).await
    } else if parents {
        Ok(find_parent_chd_romfile_by_game(transaction, game).await)
    } else {
        Ok(None)
    }
}

async fn parent_as_common(
    transaction: &mut SqliteConnection,
    parent_chd_romfile: &Option<Romfile>,
) -> Result<Option<CommonRomfile>> {
    Ok(match parent_chd_romfile {
        Some(romfile) => Some(romfile.as_common(transaction).await?),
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
    /// Removed after the files, if they leave it empty.
    folder: Option<PathBuf>,
    /// Removed with everything in it.
    tree: Option<PathBuf>,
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
        for file in self.files {
            file.delete(progress_bar, false).await?;
        }
        if let Some(folder) = self.folder
            && std::fs::read_dir(&folder)?.next().is_none()
        {
            remove_directory(progress_bar, &folder, false).await?;
        }
        if let Some(tree) = self.tree {
            remove_directory(progress_bar, &tree, false).await?;
        }
        Ok(())
    }
}

/// The tail every conversion shares: verifies the new file when `check` is
/// set, prints the diff against the old files when `diff` is set, and points
/// `romfile_id`'s row at the new file. `sources` come back as leftovers, for
/// the caller to delete once it has committed. On check failure the new file
/// is deleted and none is returned, leaving the transaction to the caller's
/// rollback. When `rename_to_source` is set the new file replaces the first
/// source in place, so nothing is left over.
#[allow(clippy::too_many_arguments)]
async fn finish_conversion<T: Check + GetRomfile>(
    transaction: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    target: &T,
    romfile_id: i64,
    check: Option<(&Option<Header>, &[&Rom])>,
    diff: Option<(&[&Rom], &[&CommonRomfile])>,
    sources: &[&CommonRomfile],
    rename_to_source: bool,
) -> Result<Option<Leftovers>> {
    if let Some((header, roms)) = check
        && target
            .check(transaction, progress_bar, header, roms)
            .await
            .is_err()
    {
        print_error(progress_bar, "Integrity check failed, reverting conversion");
        target.romfile().delete(progress_bar, false).await?;
        return Ok(None);
    }
    if let Some((roms, old_romfiles)) = diff {
        print_diff(
            transaction,
            progress_bar,
            roms,
            old_romfiles,
            &[target.romfile()],
        )
        .await?;
    }
    if rename_to_source {
        let source = sources
            .first()
            .context("Renaming to the source needs a source")?;
        // the rename replaces the source in one step, the row keeps its path
        target
            .romfile()
            .rename(progress_bar, &source.path, false)
            .await?
            .update(transaction, progress_bar, romfile_id)
            .await?;
        return Ok(Some(Leftovers::default()));
    }
    target
        .romfile()
        .update(transaction, progress_bar, romfile_id)
        .await?;
    Ok(Some(Leftovers::of(sources)))
}

/// Checks and persists a single-source conversion through `finish_conversion`:
/// on check failure the converted file is deleted and none is returned,
/// leaving the transaction to roll back. Otherwise prints the diff, updates
/// the database row, and returns the source as leftovers. When
/// rename_to_source is set the converted file replaces the source instead.
#[allow(clippy::too_many_arguments)]
async fn check_and_persist<T: Check + GetRomfile>(
    transaction: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[&Rom],
    source_romfile: &CommonRomfile,
    target: &T,
    romfile_id: i64,
    check: bool,
    header: &Option<Header>,
    diff: bool,
    rename_to_source: bool,
) -> Result<Option<Leftovers>> {
    let old_romfiles = [source_romfile];
    finish_conversion(
        transaction,
        progress_bar,
        target,
        romfile_id,
        check.then_some((header, roms)),
        diff.then_some((roms, old_romfiles.as_slice())),
        &[source_romfile],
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
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded =
            archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory).await?;
        let xso_romfile = decoded
            .inner
            .as_iso()?
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert ISOs
    for roms in isos.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(&mut transaction, romfile).await?;
        let xso_romfile = decoded
            .inner
            .as_iso()?
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert CHDs
    for roms in chds.values() {
        if roms.len() > 1 || !roms.first().unwrap().name.ends_with(ISO_EXTENSION) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let Some(decoded) =
            chd_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?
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
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            if romfile.parent_id.is_some() {
                update_romfile_parent(&mut transaction, romfile.id, None).await;
            }
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert XSOs of the opposite type
    for roms in opposite_xsos.values() {
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = xso_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
        let xso_romfile = decoded
            .inner
            .to_xso(
                progress_bar,
                &decoded.source.path.parent().unwrap(),
                xso_type,
            )
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // recompress XSOs of the same type
    if recompress {
        for roms in same_xsos.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let mut transaction = begin_transaction(connection).await;
            let rom = roms.first().unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let decoded =
                xso_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
            let new_xso_romfile = decoded
                .inner
                .to_xso(progress_bar, &tmp_directory.path(), xso_type)
                .await?;
            if let Some(leftovers) = check_and_persist(
                &mut transaction,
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
            .await?
            {
                leftovers
                    .commit_then_delete(transaction, progress_bar)
                    .await?;
            }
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
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded =
            archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory).await?;
        let nsz_romfile = decoded
            .inner
            .as_nsp()?
            .to_nsz(progress_bar, &decoded.source.path.parent().unwrap())
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert NSPs
    for roms in nsps.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(&mut transaction, romfile).await?;
        let nsz_romfile = decoded
            .inner
            .as_nsp()?
            .to_nsz(progress_bar, &decoded.source.path.parent().unwrap())
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // recompress NSZs
    if recompress {
        for roms in nszs.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let mut transaction = begin_transaction(connection).await;
            let rom = roms.first().unwrap();
            let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
            let decoded =
                nsz_to_nsp(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
            let new_nsz_romfile = decoded
                .inner
                .to_nsz(progress_bar, &tmp_directory.path())
                .await?;
            if let Some(leftovers) = check_and_persist(
                &mut transaction,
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
            .await?
            {
                leftovers
                    .commit_then_delete(transaction, progress_bar)
                    .await?;
            }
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
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded =
            archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory).await?;
        let Ok(wud_romfile) = decoded.inner.as_wud() else {
            continue;
        };
        let wux_romfile = wud_romfile
            .to_wux(progress_bar, &decoded.source.path.parent().unwrap())
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert WUDs and WUAs
    for roms in wuds.values().chain(wuas.values()) {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(&mut transaction).await?;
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
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    Ok(())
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
    for (game_id, roms) in &sets {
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
                archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory)
                    .await?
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
        let directory = sources[0].1.path.parent().unwrap().to_path_buf();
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
        let set = Pending::Set {
            roms: roms.iter().collect(),
            sources,
            ore,
            path,
            folder: own_folder.then_some(directory),
        };
        if let Some(sink) = sink.as_deref_mut() {
            pending.push(set);
            if sink.per_game {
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
            continue;
        }
        let mut transaction = begin_transaction(connection).await;
        if let Some(leftovers) =
            persist_set(&mut transaction, progress_bar, set, check, header, diff).await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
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
        let directory = sources[0].1.path.parent().unwrap().to_path_buf();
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
        let set = Pending::Set {
            roms: roms.iter().collect(),
            sources,
            ore,
            path,
            folder: None,
        };
        if let Some(sink) = sink.as_deref_mut() {
            pending.push(set);
            if sink.per_game {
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
            continue;
        }
        let mut transaction = begin_transaction(connection).await;
        if let Some(leftovers) =
            persist_set(&mut transaction, progress_bar, set, check, header, diff).await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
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
            // Every file, its ticket too, which no DAT lists, in a folder
            // named after the archive
            let folder = tmp_directory.path().join(archive.path.file_stem().unwrap());
            create_directory(progress_bar, &folder, true).await?;
            for file in archive.as_archive(progress_bar, None).await? {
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
            let mut transaction = begin_transaction(connection).await;
            if let Some((_, leftovers)) = persist_title(
                &mut transaction,
                progress_bar,
                &roms.iter().collect::<Vec<&Rom>>(),
                &[(romfile.id, archive)],
                &ore_romfile,
                None,
                check,
                header,
                diff,
            )
            .await?
            {
                leftovers
                    .commit_then_delete(transaction, progress_bar)
                    .await?;
            }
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
        let (source, ore_romfile) = if iso || cartridge {
            let decoded =
                archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory)
                    .await?;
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
            if let Some(sink) = sink.as_deref_mut() {
                drop(transaction);
                pending.push(Pending::Game {
                    roms: roms.iter().collect(),
                    source: decoded.source,
                    ore: ore_romfile,
                    romfile_id: romfile.id,
                });
                if sink.per_game {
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
                continue;
            }
            (decoded.source, ore_romfile)
        } else {
            let decoded = archive_to_cue_bin(
                &mut transaction,
                progress_bar,
                cue_roms.first().unwrap(),
                &bin_roms,
                romfile,
                &tmp_directory,
            )
            .await?;
            let ore_romfile = decoded
                .inner
                .to_ore(
                    progress_bar,
                    &decoded.source.path.parent().unwrap(),
                    compression_algorithm,
                    profile,
                )
                .await?;
            (decoded.source, ore_romfile)
        };
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &roms.iter().collect::<Vec<&Rom>>(),
            &source,
            &ore_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert CUE/BINs, the cue sheet into the ORE with its tracks
    for roms in cue_bins.values() {
        let mut transaction = begin_transaction(connection).await;
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let cue_bin_romfile = assemble_cue_bin(
            &mut transaction,
            &romfiles_by_id,
            cue_roms.first().unwrap(),
            &bin_roms,
        )
        .await?;
        let ore_romfile = cue_bin_romfile
            .to_ore(
                progress_bar,
                &cue_bin_romfile.cue_romfile.path.parent().unwrap(),
                compression_algorithm,
                profile,
            )
            .await?;
        let roms: Vec<&Rom> = roms.iter().collect();

        if check
            && ore_romfile
                .check(&mut transaction, progress_bar, header, &roms)
                .await
                .is_err()
        {
            print_error(progress_bar, "Integrity check failed, reverting conversion");
            ore_romfile.romfile.delete(progress_bar, false).await?;
            continue;
        }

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
        if let Some(sink) = sink.as_deref_mut() {
            drop(transaction);
            pending.push(Pending::Game {
                roms: roms.iter().collect(),
                source: decoded.source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            });
            if sink.per_game {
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
            continue;
        }
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &[rom],
            &decoded.source,
            &ore_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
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
        if let Some(sink) = sink.as_deref_mut() {
            drop(transaction);
            pending.push(Pending::Game {
                roms: roms.iter().collect(),
                source: decoded.source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            });
            if sink.per_game {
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
            continue;
        }
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &[rom],
            &decoded.source,
            &ore_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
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
        if let Some(sink) = sink.as_deref_mut() {
            drop(transaction);
            pending.push(Pending::Game {
                roms: vec![rom],
                source: decoded.source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            });
            if sink.per_game {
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
            continue;
        }
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &[rom],
            &decoded.source,
            &ore_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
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
        if let Some(sink) = sink.as_deref_mut() {
            drop(transaction);
            pending.push(Pending::Game {
                roms: roms.iter().collect(),
                source,
                ore: ore_romfile,
                romfile_id: romfile.id,
            });
            if sink.per_game {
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
            continue;
        }
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
            progress_bar,
            &[rom],
            &source,
            &ore_romfile,
            romfile.id,
            check,
            header,
            diff,
            false,
        )
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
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
            [(_, source)] if super::wux::has_extension(&source.path, CIA_EXTENSION) => {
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
        let mut transaction = begin_transaction(connection).await;
        if let Some((_, leftovers)) = persist_title(
            &mut transaction,
            progress_bar,
            &roms.iter().collect::<Vec<&Rom>>(),
            &sources,
            &ore_romfile,
            // a CIA's folder is the system's, never the title's alone
            cia.is_none().then_some(folder.as_path()),
            check,
            header,
            diff,
        )
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert CHDs: a DVD's ISO, or a CD's tracks with the cue sheet beside it
    for roms in chds.values() {
        // leave arcade CHDs untouched
        if roms.iter().any(|rom| rom.disk) {
            continue;
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let mut transaction = begin_transaction(connection).await;
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let romfile = romfiles_by_id
            .get(&bin_roms.first().unwrap().romfile_id.unwrap())
            .unwrap();
        if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let chd_romfile = romfile_as_chd(&mut transaction, romfile).await?;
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
                let Some(cue_rom) = cue_roms.first() else {
                    print_skip(progress_bar, "No CUE file, skipping");
                    continue;
                };
                // the DAT's cue sheet, beside the tracks under its names
                let cue_romfile = romfiles_by_id
                    .get(&cue_rom.romfile_id.unwrap())
                    .unwrap()
                    .as_common(&mut transaction)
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
        let old_romfiles = [&chd_romfile.romfile];
        let Some(mut leftovers) = finish_conversion(
            &mut transaction,
            progress_bar,
            &ore_romfile,
            romfile.id,
            check.then_some((header, roms.as_slice())),
            diff.then_some((roms.as_slice(), old_romfiles.as_slice())),
            &[&chd_romfile.romfile],
            false,
        )
        .await?
        else {
            continue;
        };
        update_romfile_parent(&mut transaction, romfile.id, None).await;
        // the cue sheet is in the ORE now
        for cue_rom in cue_roms {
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
            let mut transaction = begin_transaction(connection).await;
            let romfile = romfiles_by_id
                .get(&roms.first().unwrap().romfile_id.unwrap())
                .unwrap();
            let source = romfile.as_common(&mut transaction).await?.as_ore()?;
            let new_ore_romfile = if source.is_title()? {
                // its NUS folder, under the ORE's name, written again: with
                // the ticket kept for it since, if the ORE has none
                let folder = tmp_directory
                    .path()
                    .join(source.romfile.path.file_stem().unwrap());
                source.extract_files(progress_bar, &folder).await?;
                title_to_ore(
                    &mut transaction,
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
            if let Some(leftovers) = check_and_persist(
                &mut transaction,
                progress_bar,
                &roms.iter().collect::<Vec<&Rom>>(),
                &source.romfile,
                &new_ore_romfile,
                romfile.id,
                check,
                header,
                diff,
                true,
            )
            .await?
            {
                leftovers
                    .commit_then_delete(transaction, progress_bar)
                    .await?;
            }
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

/// A game written into the store, checked and persisted once its batch is
/// committed: its ORE, of one file or of a set of several.
enum Pending<'a> {
    Game {
        roms: Vec<&'a Rom>,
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
        let mut transaction = begin_transaction(connection).await;
        let persisted = match game {
            Pending::Game {
                roms,
                source,
                ore,
                romfile_id,
            } => {
                check_and_persist(
                    &mut transaction,
                    progress_bar,
                    &roms,
                    &source,
                    &ore,
                    romfile_id,
                    check,
                    header,
                    diff,
                    false,
                )
                .await?
            }
            set @ Pending::Set { .. } => {
                persist_set(&mut transaction, progress_bar, set, check, header, diff).await?
            }
        };
        if let Some(leftovers) = persisted {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }
    Ok(())
}

/// Persist a game of several ROMs, `set`, as a title is: its ORE checked
/// against its ROMs, which then point at it, the files it was made from left
/// over for the caller to delete once committed, and the ORE named after the
/// game, replacing a source already under that name.
async fn persist_set(
    transaction: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    set: Pending<'_>,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<Option<Leftovers>> {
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
    let Some((ore_romfile_id, mut leftovers)) = persist_title(
        transaction,
        progress_bar,
        &roms,
        &sources,
        &ore,
        folder.as_deref(),
        check,
        header,
        diff,
    )
    .await?
    else {
        return Ok(None);
    };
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
    Ok(Some(leftovers))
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

/// Check a Wii U title's ORE, or a set's, against its `roms`, then point
/// them at it and drop the rows of the files it was made from, `sources`, by
/// romfile ID. The ORE's romfile ID and those files left over, with the
/// title's ticket when the ORE holds it and their `folder` once empty, for
/// the caller to delete once committed; or none when it failed its check.
#[allow(clippy::too_many_arguments)]
async fn persist_title(
    transaction: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &[&Rom],
    sources: &[(i64, CommonRomfile)],
    ore_romfile: &OreRomfile,
    folder: Option<&Path>,
    check: bool,
    header: &Option<Header>,
    diff: bool,
) -> Result<Option<(i64, Leftovers)>> {
    let system_id = match roms.first() {
        Some(rom) => Some(find_game_by_id(transaction, rom.game_id).await.system_id),
        None => None,
    };
    if check
        && ore_romfile
            .check(transaction, progress_bar, header, roms)
            .await
            .is_err()
    {
        print_error(progress_bar, "Integrity check failed, reverting conversion");
        ore_romfile.romfile.delete(progress_bar, false).await?;
        return Ok(None);
    }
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
        tree: None,
    };
    Ok(Some((ore_romfile_id, leftovers)))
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
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded =
            archive_to_common(&mut transaction, progress_bar, rom, romfile, &tmp_directory).await?;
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
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert ISOs
    for roms in isos.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(&mut transaction, romfile).await?;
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
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // recompress RVZs
    if recompress {
        for roms in rvzs.values() {
            let tmp_directory = create_tmp_directory(connection).await?;
            let mut transaction = begin_transaction(connection).await;

            for rom in roms {
                let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
                let decoded =
                    rvz_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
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
                    &mut transaction,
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

            commit_transaction(transaction).await;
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
    for roms in archives.values() {
        let mut transaction = begin_transaction(connection).await;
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
        let archive_romfiles = romfile
            .as_common(&mut transaction)
            .await?
            .as_archive(progress_bar, None)
            .await?;
        // an arcade game's or a NUS title's files go in a folder of their own
        let in_folder = system.arcade || roms.iter().any(|rom| is_tmd_name(&rom.name));
        let roms: Vec<&Rom> = roms
            .iter()
            .filter(|rom| rom.romfile_id.unwrap() == romfile.id)
            .collect();

        let destination_directory = match in_folder {
            true => {
                let romfile_path = &archive_romfiles.first().unwrap().romfile.path;
                let directory = romfile_path
                    .parent()
                    .unwrap()
                    .join(romfile_path.file_stem().unwrap());
                create_directory(progress_bar, &directory, false).await?;
                directory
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

        let mut common_romfiles: Vec<CommonRomfile> = vec![];
        for rom in &roms {
            common_romfiles.push(
                archive_romfiles
                    .iter()
                    .find(|archive_romfile| archive_romfile.path == rom.name)
                    .unwrap()
                    .to_common(progress_bar, &destination_directory)
                    .await?,
            );
        }

        if check {
            let mut error = false;
            for (common_romfile, rom) in common_romfiles
                .iter()
                .zip(roms.iter())
                .collect::<Vec<(&CommonRomfile, &&Rom)>>()
            {
                if common_romfile
                    .check(&mut transaction, progress_bar, header, &[rom])
                    .await
                    .is_err()
                {
                    error = true;
                    break;
                };
            }
            if error {
                print_error(progress_bar, "Integrity check failed, reverting conversion");
                for common_romfile in common_romfiles {
                    common_romfile.delete(progress_bar, false).await?;
                }
                continue;
            }
        }

        for (common_romfile, rom) in common_romfiles
            .iter()
            .zip(roms.iter())
            .collect::<Vec<(&CommonRomfile, &&Rom)>>()
        {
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

        delete_romfile_by_id(&mut transaction, romfile.id).await;

        Leftovers::of(&[&archive_romfiles.first().unwrap().romfile])
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert CHDs
    for roms in chds.values() {
        // leave arcade CHDs untouched
        if roms.iter().any(|rom| rom.disk) {
            continue;
        }
        let mut transaction = begin_transaction(connection).await;
        let (cue_roms, bin_roms): (Vec<&Rom>, Vec<&Rom>) = roms
            .iter()
            .partition(|rom| rom.name.ends_with(CUE_EXTENSION));
        let mut romfiles: Vec<&Romfile> = bin_roms
            .iter()
            .map(|rom| romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap())
            .collect();
        romfiles.dedup();
        if romfiles.len() > 1 {
            bail!("Multiple CHDs found");
        }
        let romfile = romfiles.first().unwrap();
        if !find_romfiles_by_parent_id(&mut transaction, romfile.id)
            .await
            .is_empty()
            || lineage.has_children(romfile.id)
        {
            print_skip(progress_bar, "CHD has children, skipping");
            continue;
        }
        let chd_romfile = romfile_as_chd(&mut transaction, romfile).await?;
        let leftovers = match chd_romfile.chd_type {
            ChdType::Cd => {
                let cue_romfile = romfiles_by_id
                    .get(&cue_roms.first().unwrap().romfile_id.unwrap())
                    .unwrap()
                    .as_common(&mut transaction)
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
                            .check(&mut transaction, progress_bar, header, &[bin_rom])
                            .await
                            .is_err()
                        {
                            error = true;
                            break;
                        };
                    }
                    if error {
                        print_error(progress_bar, "Integrity check failed, reverting conversion");
                        if cue_roms.is_empty() {
                            cue_bin_romfile
                                .cue_romfile
                                .delete(progress_bar, false)
                                .await?;
                        }
                        for bin_romfile in cue_bin_romfile.bin_romfiles {
                            bin_romfile.delete(progress_bar, false).await?;
                        }
                        continue;
                    }
                }

                if cue_roms.is_empty() {
                    cue_bin_romfile
                        .cue_romfile
                        .delete(progress_bar, false)
                        .await?;
                }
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
            }
            ChdType::Dvd | ChdType::Hd | ChdType::Ld => {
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
                let check_roms = roms.iter().collect::<Vec<&Rom>>();
                let Some(leftovers) = finish_conversion(
                    &mut transaction,
                    progress_bar,
                    &extracted,
                    romfile.id,
                    check.then_some((header, check_roms.as_slice())),
                    None,
                    &[&chd_romfile.romfile],
                    false,
                )
                .await?
                else {
                    continue;
                };
                if romfile.parent_id.is_some() {
                    update_romfile_parent(&mut transaction, romfile.id, None).await;
                }
                leftovers
            }
        };

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    // convert CSOs/ZSOs
    for roms in csos.values().chain(zsos.values()) {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let xso_romfile = romfile.as_common(&mut transaction).await?.as_xso().await?;
        let iso_romfile = xso_romfile
            .to_iso(progress_bar, &xso_romfile.romfile.path.parent().unwrap())
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert NSZs
    for roms in nszs.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let nsz_romfile = romfile.as_common(&mut transaction).await?.as_nsz()?;
        let nsp_romfile = nsz_romfile
            .to_nsp(progress_bar, &nsz_romfile.romfile.path.parent().unwrap())
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert OREs
    for roms in ores.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let ore_romfile = romfile.as_common(&mut transaction).await?.as_ore()?;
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
                        .check(&mut transaction, progress_bar, header, &[rom])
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
            let persisted = match original.clone().as_psv() {
                Ok(psv_romfile) => {
                    check_and_persist(
                        &mut transaction,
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
                    .await?
                }
                Err(_) => {
                    check_and_persist(
                        &mut transaction,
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
                    .await?
                }
            };
            if let Some(leftovers) = persisted {
                leftovers
                    .commit_then_delete(transaction, progress_bar)
                    .await?;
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
                    .check(&mut transaction, progress_bar, header, &[rom])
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
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let rvz_romfile = romfile.as_common(&mut transaction).await?.as_rvz()?;
        let iso_romfile = rvz_romfile
            .to_iso(progress_bar, &rvz_romfile.romfile.path.parent().unwrap())
            .await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    // convert WUXs and WUAs, to the WUD named as the DAT names it
    for roms in wuxs.values() {
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let source = romfile.as_common(&mut transaction).await?;
        let path = source.path.parent().unwrap().join(&rom.name);
        let wud_romfile = disc_to_wud(progress_bar, source.clone(), &path).await?;
        if let Some(leftovers) = check_and_persist(
            &mut transaction,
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
        .await?
        {
            leftovers
                .commit_then_delete(transaction, progress_bar)
                .await?;
        }
    }

    Ok(())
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
