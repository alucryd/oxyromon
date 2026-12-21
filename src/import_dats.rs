use super::common::*;
use super::database::*;
use super::import_roms::{RomImport, UnattendedMode, import_orphan_rom, import_rom};
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::util::*;
use anyhow::{Context, Result, anyhow, bail};
use clap::value_parser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use console::Style;
use indicatif::ProgressBar;
use quick_xml::de;
use rayon::prelude::*;
use rust_embed::RustEmbed;
use serde::Serialize;
use shiratsu_naming::naming::TokenizedName;
use shiratsu_naming::naming::nointro::{NoIntroName, NoIntroToken};
use shiratsu_naming::naming::tosec::{TOSECName, TOSECToken};
use shiratsu_naming::region::Region;
use sqlx::sqlite::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::io;
use std::ops::Range;
use std::path::Path;
use std::path::PathBuf;
use std::str;
use tokio::fs;
use vec_drain_where::VecDrainWhereExt;
use walkdir::WalkDir;
use zip::ZipArchive;

#[derive(RustEmbed)]
#[folder = "data/"]
struct Assets;

#[derive(Clone, Debug, Serialize)]
pub struct ImportSummary {
    pub system_name: String,
    pub system_version: String,
    pub game_count: usize,
}

pub fn subcommand() -> Command {
    Command::new("import-dats")
        .about("Parse and import Logiqx DAT files into oxyromon")
        .arg(
            Arg::new("DATS")
                .help("Set the DAT files to import")
                .required(true)
                .num_args(1..)
                .index(1)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("INFO")
                .short('i')
                .long("info")
                .help("Show the DAT information and exit")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("UPDATE")
                .short('u')
                .long("update")
                .help("Only import DAT files for systems already in the database")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("INTO")
                .long("into")
                .help("Import the DAT's games into an existing system as custom games, which its official DAT updates keep")
                .required(false)
                .num_args(1)
                .conflicts_with_all(["UPDATE", "NAME", "EXTENSION", "ARCADE", "FORCE"]),
        )
        .arg(
            Arg::new("SKIP_HEADER")
                .short('s')
                .long("skip-header")
                .help("Skip parsing the header even if the system has one")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("FORCE")
                .short('f')
                .long("force")
                .help("Force import of outdated DAT files")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("NAME")
                .short('n')
                .long("name")
                .help("Customize the system name")
                .required(false)
                .num_args(1)
                .conflicts_with("UPDATE"),
        )
        .arg(
            Arg::new("EXTENSION")
                .short('e')
                .long("extension")
                .help("Customize the system extension")
                .required(false)
                .num_args(1)
                .conflicts_with("UPDATE"),
        )
        .arg(
            Arg::new("ARCADE")
                .short('a')
                .long("arcade")
                .help("Import as arcade systems, for DATs that list games instead of machines")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let (zip_paths, mut dat_paths): (Vec<PathBuf>, Vec<PathBuf>) = matches
        .get_many::<PathBuf>("DATS")
        .unwrap()
        .cloned()
        .partition(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(ZIP_EXTENSION))
        });

    let tmp_directory = create_tmp_directory(connection).await?;
    for zip_path in zip_paths {
        let mut reader = get_reader_sync(&zip_path)?;
        let mut zip_archive = ZipArchive::new(&mut reader).context("Failed to read ZIP")?;
        zip_archive
            .extract(&tmp_directory)
            .context("Failed to extract ZIP")?;
        // walk the extracted tree to find all .dat files, including in subdirectories
        let walker = WalkDir::new(tmp_directory.path()).into_iter();
        for entry in walker.filter_map(|e| e.ok()) {
            if entry.path().is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(DAT_EXTENSION))
            {
                dat_paths.push(entry.path().to_path_buf());
            }
        }
    }

    // deduplicate dat paths that may have been found multiple times
    dat_paths.sort();
    dat_paths.dedup();

    let update = matches.get_flag("UPDATE");
    let into = matches.get_one::<String>("INTO");

    if let Some(into) = into
        && find_system_by_name(connection, into).await.is_none()
    {
        print_error(progress_bar, &format!("Unknown system \"{}\"", into));
        return Ok(());
    }

    let custom_name = matches.get_one::<String>("NAME");
    if let Some(custom_name) = custom_name {
        if dat_paths.len() > 1 {
            print_error(
                progress_bar,
                "Custom system name requires a single DAT file",
            );
            return Ok(());
        }
        if find_system_by_name(connection, custom_name).await.is_some() {
            print_error(
                progress_bar,
                "Custom system name must not match a known system name",
            );
            return Ok(());
        }
    }

    let custom_extension = matches.get_one::<String>("EXTENSION");
    if custom_extension.is_some() && dat_paths.len() > 1 {
        print_error(
            progress_bar,
            "Custom system extension requires a single DAT file",
        );
        return Ok(());
    }

    for dat_path in dat_paths {
        print_header(
            progress_bar,
            &format!(
                "Processing \"{}\"",
                dat_path.file_name().unwrap().to_string_lossy()
            ),
        );
        let (datfile_xml, detector_xml) = parse_dat(
            progress_bar,
            &get_canonicalized_path(&dat_path).await?,
            matches.get_flag("SKIP_HEADER") || into.is_some(),
        )
        .await?;

        // in update mode, skip systems that are not already in the database
        if update {
            let system_name = &datfile_xml.system.name;
            if find_system_by_name(connection, system_name).await.is_none() {
                print_skip(
                    progress_bar,
                    &format!("Skipping unknown system \"{}\"", system_name),
                );
                print_separator(progress_bar);
                continue;
            }
        }

        if custom_extension.is_some() {
            let games = if !datfile_xml.machines.is_empty() {
                &datfile_xml.machines
            } else {
                &datfile_xml.games
            };

            for game in games {
                if game.roms.len() + game.disks.len() > 1 {
                    print_error(
                        progress_bar,
                        "Custom extension cannot be used with games that have multiple ROMs",
                    );
                    return Ok(());
                }
            }
        }

        if !matches.get_flag("INFO") {
            match into {
                Some(into) => {
                    import_dat_into(connection, progress_bar, &datfile_xml, into).await?;
                }
                None => {
                    import_dat(
                        connection,
                        progress_bar,
                        &datfile_xml,
                        &detector_xml,
                        custom_name,
                        custom_extension,
                        matches.get_flag("FORCE"),
                        matches.get_flag("ARCADE"),
                    )
                    .await?;
                }
            }
        }
        print_separator(progress_bar);
    }
    Ok(())
}

pub async fn parse_dat<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    dat_path: &P,
    skip_header: bool,
) -> Result<(DatfileXml, Option<DetectorXml>)> {
    let mut datfile_xml: DatfileXml = de::from_reader(&mut get_reader_sync(dat_path)?)
        .context("Failed to deserialize DAT file")?;
    if datfile_xml.system.name.is_empty() {
        // MAME's -listxml output has no header: name the system after the file
        let Some(build) = datfile_xml.build.take() else {
            bail!("Failed to deserialize DAT file: missing header or MAME build attribute");
        };
        let name = dat_path
            .as_ref()
            .file_stem()
            .and_then(|stem| stem.to_str())
            .context("Failed to retrieve DAT file name")?
            .to_owned();
        datfile_xml.system.description = name.clone();
        datfile_xml.system.name = name;
        datfile_xml.system.version = build;
    }

    // print information
    let label_style = Style::new().for_stderr().dim();
    print_info(
        progress_bar,
        &format!(
            "{} {}",
            label_style.apply_to("System:"),
            datfile_xml.system.name,
        ),
    );
    print_info(
        progress_bar,
        &format!(
            "{} {}",
            label_style.apply_to("Version:"),
            datfile_xml.system.version,
        ),
    );
    if !datfile_xml.machines.is_empty() {
        print_info(
            progress_bar,
            &format!(
                "{} {}",
                label_style.apply_to("Games:"),
                datfile_xml.machines.len(),
            ),
        );
    } else {
        print_info(
            progress_bar,
            &format!(
                "{} {}",
                label_style.apply_to("Games:"),
                datfile_xml.games.len(),
            ),
        );
    }

    let mut detector_xml = None;
    if !skip_header
        && let Some(clr_mame_pro_xml) = &datfile_xml
            .system
            .clrmamepros
            .iter()
            .find(|clrmamepro| clrmamepro.header.is_some())
    {
        print_subheader(progress_bar, "Processing header");
        if let Some(header_file_name) = &clr_mame_pro_xml.header {
            let header_file_path = dat_path.as_ref().parent().unwrap().join(header_file_name);
            if header_file_path.is_file() {
                let header_file = open_file_sync(&header_file_path.as_path())?;
                let reader = io::BufReader::new(header_file);
                detector_xml = de::from_reader(reader).expect("Failed to parse header file");
            } else {
                let header_file = Assets::get(header_file_name).unwrap();
                detector_xml = de::from_str(str::from_utf8(header_file.data.as_ref()).unwrap())
                    .expect("Failed to parse header file");
            }
        }
    };

    Ok((datfile_xml, detector_xml))
}

#[allow(clippy::too_many_arguments)]
pub async fn import_dat(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    datfile_xml: &DatfileXml,
    detector_xml: &Option<DetectorXml>,
    custom_name: Option<&String>,
    custom_extension: Option<&String>,
    force: bool,
    arcade: bool,
) -> Result<Option<ImportSummary>> {
    // the system's name becomes a directory under the ROM one: one that
    // climbs out must fail the import, not follow the files into it
    if !is_safe_relative_name(&datfile_xml.system.name) {
        bail!(
            "System \"{}\" has a name outside the ROM directory, check your DAT file",
            datfile_xml.system.name
        );
    }
    print_subheader(progress_bar, "Processing system");

    let game_count = if !datfile_xml.machines.is_empty() {
        datfile_xml.machines.len()
    } else {
        datfile_xml.games.len()
    };

    let mut transaction = begin_transaction(connection).await;

    // persist system
    let (system_id, arcade) = match create_or_update_system(
        &mut transaction,
        progress_bar,
        &datfile_xml.system,
        custom_name,
        custom_extension,
        arcade || !datfile_xml.machines.is_empty(),
        force,
    )
    .await
    {
        Some(system) => system,
        None => return Ok(None),
    };

    // persist header
    if let Some(detector_xml) = detector_xml {
        create_or_update_header(&mut transaction, detector_xml, system_id).await;
    }

    // persist games
    progress_bar.set_style(get_count_progress_style());
    if !datfile_xml.machines.is_empty() {
        progress_bar.set_length(datfile_xml.machines.len() as u64);
    } else {
        progress_bar.set_length(datfile_xml.games.len() as u64);
    }

    let games_xml = if !datfile_xml.machines.is_empty() {
        &datfile_xml.machines
    } else {
        &datfile_xml.games
    };
    // read before the update changes the games
    let gdi_romfile_ids = find_romfile_ids_of_gdi_games(&mut transaction, system_id).await;
    print_subheader(progress_bar, "Deleting old games");
    // a cue sheet names the ROMs it goes with, which a rename deletes
    let (mut deleted_roms, replacements) =
        delete_old_games(&mut transaction, games_xml, system_id, false).await;
    let mut orphan_romfile_ids: Vec<i64> = deleted_roms
        .iter()
        .filter_map(|rom| rom.romfile_id)
        .collect();
    print_subheader(progress_bar, "Processing games");
    orphan_romfile_ids.append(
        &mut create_or_update_games(
            &mut transaction,
            games_xml,
            system_id,
            arcade,
            progress_bar,
            &mut deleted_roms,
            false,
        )
        .await?,
    );
    finish_replacements(&mut transaction, system_id, &replacements).await?;

    progress_bar.set_style(get_none_progress_style());
    progress_bar.reset();

    // reimport orphan romfiles
    if !orphan_romfile_ids.is_empty() {
        print_subheader(progress_bar, "Processing orphan romfiles");
        orphan_romfile_ids.dedup();
        reimport_orphan_romfiles(
            &mut transaction,
            progress_bar,
            system_id,
            orphan_romfile_ids,
            &deleted_roms,
            &gdi_romfile_ids,
        )
        .await?;
    }

    // create necessary directories
    let system = find_system_by_id(&mut transaction, system_id).await;
    get_system_directory(&mut transaction, &system).await?;
    get_trash_directory(&mut transaction, Some(&system)).await?;

    // update games and systems completion
    compute_system_completion(&mut transaction, progress_bar, &system).await?;

    commit_transaction(transaction).await;

    Ok(Some(ImportSummary {
        system_name: datfile_xml.system.name.clone(),
        system_version: datfile_xml.system.version.clone(),
        game_count,
    }))
}

/// Imports a supplement DAT's games into an existing system as custom games: the system's name,
/// version and header are left alone, the DAT's version decides nothing, and no game is deleted
/// but a custom game it renames, one of another name with the same ROM set — a supplement lists
/// what to add, not what the system holds. A game whose name is already an official game of the
/// system is refused.
pub async fn import_dat_into(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    datfile_xml: &DatfileXml,
    into: &str,
) -> Result<ImportSummary> {
    let system = find_system_by_name(connection, into)
        .await
        .ok_or_else(|| anyhow!("Unknown system \"{}\"", into))?;

    let games_xml = if !datfile_xml.machines.is_empty() {
        &datfile_xml.machines
    } else {
        &datfile_xml.games
    };
    let game_count = games_xml.len();

    let mut transaction = begin_transaction(connection).await;

    progress_bar.set_style(get_count_progress_style());
    progress_bar.set_length(game_count as u64);

    // read before the update changes the games
    let gdi_romfile_ids = find_romfile_ids_of_gdi_games(&mut transaction, system.id).await;
    // a custom game this one renames, its ROM set the same
    print_subheader(progress_bar, "Deleting renamed games");
    let (mut deleted_roms, replacements) =
        delete_old_games(&mut transaction, games_xml, system.id, true).await;
    let mut orphan_romfile_ids: Vec<i64> = deleted_roms
        .iter()
        .filter_map(|rom| rom.romfile_id)
        .collect();
    print_subheader(progress_bar, "Processing games");
    orphan_romfile_ids.append(
        &mut create_or_update_games(
            &mut transaction,
            games_xml,
            system.id,
            system.arcade,
            progress_bar,
            &mut deleted_roms,
            true,
        )
        .await?,
    );
    finish_replacements(&mut transaction, system.id, &replacements).await?;

    progress_bar.set_style(get_none_progress_style());
    progress_bar.reset();

    if !orphan_romfile_ids.is_empty() {
        print_subheader(progress_bar, "Processing orphan romfiles");
        orphan_romfile_ids.dedup();
        reimport_orphan_romfiles(
            &mut transaction,
            progress_bar,
            system.id,
            orphan_romfile_ids,
            &deleted_roms,
            &gdi_romfile_ids,
        )
        .await?;
    }

    let system = find_system_by_id(&mut transaction, system.id).await;
    get_system_directory(&mut transaction, &system).await?;
    get_trash_directory(&mut transaction, Some(&system)).await?;
    compute_system_completion(&mut transaction, progress_bar, &system).await?;

    commit_transaction(transaction).await;

    Ok(ImportSummary {
        system_name: system.name.clone(),
        system_version: system.version.clone(),
        game_count,
    })
}

fn get_regions_from_game_name(name: &str) -> Result<String> {
    match NoIntroName::try_parse(name) {
        Ok(v) => {
            for token in v.iter() {
                if let NoIntroToken::Region {
                    region_strings: _,
                    regions,
                } = token
                {
                    return Ok(Region::to_normalized_region_string(regions));
                }
            }
        }
        Err(_) => match TOSECName::try_parse(name) {
            Ok(v) => {
                for token in v.iter() {
                    if let TOSECToken::Region {
                        region_strings: _,
                        regions,
                    } = token
                    {
                        return Ok(Region::to_normalized_region_string(regions));
                    }
                }
            }
            Err(e) => {
                return Err(anyhow!("Failed to parse name: {}", e));
            }
        },
    };
    Ok(String::from(""))
}

async fn create_or_update_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system_xml: &SystemXml,
    custom_name: Option<&String>,
    custom_extension: Option<&String>,
    arcade: bool,
    force: bool,
) -> Option<(i64, bool)> {
    match find_system_by_name(connection, &system_xml.name).await {
        Some(system) => {
            if is_update(progress_bar, &system.version, &system_xml.version) || force {
                // An update keeps the system's customizations, arcade included,
                // unless new ones are given; a forced import applies them as
                // given, which reverts them when none are.
                let (custom_name, custom_extension, arcade) = if force {
                    (custom_name, custom_extension, arcade)
                } else {
                    (
                        custom_name.or(system.custom_name.as_ref()),
                        custom_extension.or(system.custom_extension.as_ref()),
                        arcade || system.arcade,
                    )
                };
                update_system_from_xml(
                    connection,
                    system.id,
                    system_xml,
                    custom_name,
                    custom_extension,
                    arcade,
                )
                .await;
                Some((system.id, arcade))
            } else {
                None
            }
        }
        None => Some((
            create_system_from_xml(
                connection,
                system_xml,
                custom_name,
                custom_extension,
                arcade,
            )
            .await,
            arcade,
        )),
    }
}

async fn create_or_update_header(
    connection: &mut SqliteConnection,
    detector_xml: &DetectorXml,
    system_id: i64,
) {
    let header_id = match find_header_by_system_id(connection, system_id).await {
        Some(header) => {
            update_header_from_xml(connection, header.id, detector_xml, system_id).await;
            delete_rules_by_header_id(connection, header.id).await;
            header.id
        }
        None => create_header_from_xml(connection, detector_xml, system_id).await,
    };
    for data_xml in &detector_xml.rule.data {
        create_rule_from_xml(connection, data_xml, header_id).await;
    }
}

/// Returns the ROM files left without a ROM, and adds the ROMs it deletes to `deleted_roms`.
/// In `custom` mode the games are created as custom: a name that is already an official game of
/// the system is refused, a name that parses as no region gets none rather than being dropped,
/// and a clone may name a parent the supplement doesn't list as long as the system has it.
async fn create_or_update_games(
    connection: &mut SqliteConnection,
    games_xml: &[GameXml],
    system_id: i64,
    arcade: bool,
    progress_bar: &ProgressBar,
    deleted_roms: &mut Vec<Rom>,
    custom: bool,
) -> Result<Vec<i64>> {
    // a game's name becomes a directory under the system one: one that
    // climbs out must fail the import, not follow the files into it
    if let Some(game_xml) = games_xml
        .iter()
        .find(|game_xml| !is_safe_relative_name(&game_xml.name))
    {
        bail!(
            "Game \"{}\" has a name outside the system directory, check your DAT file",
            game_xml.name
        );
    }
    let mut orphan_romfile_ids: Vec<i64> = vec![];
    let (mut parent_games_xml, mut child_games_xml): (Vec<&GameXml>, Vec<&GameXml>) = games_xml
        .par_iter()
        .partition(|game_xml| game_xml.cloneof.is_none() && game_xml.romof.is_none());
    for game_xml in &parent_games_xml {
        let game = find_game_by_name_and_bios_and_system_id(
            connection,
            &game_xml.name,
            game_xml.isbios,
            system_id,
        )
        .await;
        if custom && game.as_ref().is_some_and(|game| !game.custom) {
            print_warning(
                progress_bar,
                &format!(
                    "Game \"{}\" is already an official game, it cannot be added as a custom game",
                    game_xml.name
                ),
            );
            progress_bar.inc(1);
            continue;
        }
        let mut regions = String::new();
        if !arcade {
            match get_regions_from_game_name(&game_xml.name) {
                Ok(s) => regions.push_str(&s),
                Err(err) if !custom => {
                    print_warning(progress_bar, &format!("{:#}", err));
                    progress_bar.inc(1);
                    continue;
                }
                // A supplement names its games as its owner pleases: regions are a bonus there,
                // not a gate.
                Err(_) => {}
            }
        }
        let game_id = match game {
            Some(game) => {
                update_game_from_xml(
                    connection, game.id, game_xml, &regions, system_id, None, None, custom,
                )
                .await;
                game.id
            }
            None => {
                create_game_from_xml(
                    connection, game_xml, &regions, system_id, None, None, custom,
                )
                .await
            }
        };
        if !game_xml.roms.is_empty() {
            orphan_romfile_ids.append(
                &mut create_or_update_roms(
                    connection,
                    progress_bar,
                    &game_xml.roms,
                    game_xml.isbios,
                    false,
                    game_id,
                )
                .await?,
            );
        }
        if !game_xml.disks.is_empty() {
            orphan_romfile_ids.append(
                &mut create_or_update_roms(
                    connection,
                    progress_bar,
                    &game_xml.disks,
                    game_xml.isbios,
                    true,
                    game_id,
                )
                .await?,
            );
        }
        let old_roms = delete_old_roms(
            connection,
            &[
                game_xml.roms.iter().collect::<Vec<&RomXml>>(),
                game_xml.disks.iter().collect::<Vec<&RomXml>>(),
            ]
            .concat(),
            game_id,
        )
        .await;
        orphan_romfile_ids.extend(old_roms.iter().filter_map(|rom| rom.romfile_id));
        deleted_roms.extend(old_roms);
        progress_bar.inc(1)
    }
    // A supplement clones from games the system already has as often as from its own: a parent
    // it doesn't list still resolves, it is simply not one this import creates.
    let mut known_parent_names: HashSet<String> = HashSet::new();
    if custom {
        let game_names: HashSet<&str> = games_xml
            .iter()
            .map(|game_xml| game_xml.name.as_str())
            .collect();
        let unlisted_parent_names: HashSet<&String> = child_games_xml
            .iter()
            .filter_map(|game_xml| game_xml.cloneof.as_ref().or(game_xml.romof.as_ref()))
            .filter(|name| !game_names.contains(name.as_str()))
            .collect();
        for name in unlisted_parent_names {
            if find_game_by_name_and_bios_and_system_id(connection, name, false, system_id)
                .await
                .is_some()
                || find_game_by_name_and_bios_and_system_id(connection, name, true, system_id)
                    .await
                    .is_some()
            {
                known_parent_names.insert(name.clone());
            }
        }
    }
    while !child_games_xml.is_empty() {
        let parent_game_names: Vec<&str> = parent_games_xml
            .par_iter()
            .map(|game_xml| game_xml.name.as_str())
            .collect();
        parent_games_xml = child_games_xml
            .e_drain_where(|&mut child_game_xml| {
                let parent_name = child_game_xml
                    .cloneof
                    .as_ref()
                    .or(child_game_xml.romof.as_ref())
                    .unwrap()
                    .as_str();
                parent_game_names.contains(&parent_name) || known_parent_names.contains(parent_name)
            })
            .collect();
        if parent_games_xml.is_empty() {
            for child_game_xml in &child_games_xml {
                print_warning(
                    progress_bar,
                    &format!(
                        "Game \"{}\" has an invalid parent: \"{}\"",
                        child_game_xml.name,
                        child_game_xml
                            .cloneof
                            .as_ref()
                            .or(child_game_xml.romof.as_ref())
                            .unwrap()
                            .as_str(),
                    ),
                );
            }
            break;
        }
        for game_xml in &parent_games_xml {
            let game = find_game_by_name_and_bios_and_system_id(
                connection,
                &game_xml.name,
                game_xml.isbios,
                system_id,
            )
            .await;
            if custom && game.as_ref().is_some_and(|game| !game.custom) {
                print_warning(
                    progress_bar,
                    &format!(
                        "Game \"{}\" is already an official game, it cannot be added as a custom game",
                        game_xml.name
                    ),
                );
                progress_bar.inc(1);
                continue;
            }
            // sometimes romof refers to games that aren't bioses
            let parent_game = match game_xml.cloneof.as_ref() {
                Some(name) => {
                    find_game_by_name_and_bios_and_system_id(connection, name, false, system_id)
                        .await
                }
                None => match game_xml.romof.as_ref() {
                    Some(name) => {
                        find_game_by_name_and_bios_and_system_id(connection, name, false, system_id)
                            .await
                    }
                    None => None,
                },
            };
            let bios_game: Option<Game> = match game_xml.romof.as_ref() {
                Some(name) => {
                    find_game_by_name_and_bios_and_system_id(connection, name, true, system_id)
                        .await
                }
                None => None,
            };
            let mut regions = String::new();
            if !arcade {
                match get_regions_from_game_name(&game_xml.name) {
                    Ok(s) => regions.push_str(&s),
                    Err(err) if !custom => {
                        print_warning(progress_bar, &format!("{:#}", err));
                        progress_bar.inc(1);
                        continue;
                    }
                    // A supplement names its games as its owner pleases: regions are a bonus
                    // there, not a gate.
                    Err(_) => {}
                }
            }
            let game_id = match game {
                Some(game) => {
                    update_game_from_xml(
                        connection,
                        game.id,
                        game_xml,
                        &regions,
                        system_id,
                        parent_game.map(|game| game.id),
                        bios_game.map(|game| game.id),
                        custom,
                    )
                    .await;
                    game.id
                }
                None => {
                    create_game_from_xml(
                        connection,
                        game_xml,
                        &regions,
                        system_id,
                        parent_game.map(|game| game.id),
                        bios_game.map(|game| game.id),
                        custom,
                    )
                    .await
                }
            };
            if !game_xml.roms.is_empty() {
                orphan_romfile_ids.append(
                    &mut create_or_update_roms(
                        connection,
                        progress_bar,
                        &game_xml.roms,
                        game_xml.isbios,
                        false,
                        game_id,
                    )
                    .await?,
                );
            }
            if !game_xml.disks.is_empty() {
                orphan_romfile_ids.append(
                    &mut create_or_update_roms(
                        connection,
                        progress_bar,
                        &game_xml.disks,
                        game_xml.isbios,
                        true,
                        game_id,
                    )
                    .await?,
                );
            }
            let old_roms = delete_old_roms(
                connection,
                &[
                    game_xml.roms.iter().collect::<Vec<&RomXml>>(),
                    game_xml.disks.iter().collect::<Vec<&RomXml>>(),
                ]
                .concat(),
                game_id,
            )
            .await;
            orphan_romfile_ids.extend(old_roms.iter().filter_map(|rom| rom.romfile_id));
            deleted_roms.extend(old_roms);
            progress_bar.inc(1)
        }
    }
    Ok(orphan_romfile_ids)
}

/// Whether a ROM is in its original format, which conversions start from: a
/// disk is a CHD, and a name with a converted format's extension is that
/// format. A name without an extension is original, as a NUS title's
/// contents, named by their bare ID, are.
fn is_original(name: &str, disk: bool) -> bool {
    !disk
        && PathBuf::from(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_none_or(|extension| !NON_ORIGINAL_EXTENSIONS.contains(&extension))
}

async fn create_or_update_roms(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms_xml: &[RomXml],
    bios: bool,
    disk: bool,
    game_id: i64,
) -> Result<Vec<i64>> {
    // a ROM's name becomes a path under the game's directory, or under the
    // system one: a leading `/` would replace the base in the join done by
    // import and export, so it must not be persisted at all
    if let Some(rom_xml) = roms_xml
        .iter()
        .find(|rom_xml| !is_safe_relative_name(&rom_xml.name))
    {
        bail!(
            "ROM \"{}\" has a name outside the system directory, check your DAT file",
            rom_xml.name
        );
    }
    let mut orphan_romfile_ids: Vec<i64> = vec![];
    for rom_xml in roms_xml {
        // skip nodump roms
        if rom_xml.status.as_deref() == Some("nodump") {
            continue;
        }
        // find parent rom if needed
        let mut rom_parent_bios = false;
        let mut rom_parent_id = None;
        if rom_xml.merge.is_some()
            && let Some(crc) = &rom_xml.crc
        {
            let game = find_game_by_id(connection, game_id).await;
            let mut game_ids: Vec<i64> = vec![];
            if let Some(bios_id) = game.bios_id {
                game_ids.push(bios_id);
            }
            if let Some(parent_id) = game.parent_id {
                game_ids.push(parent_id);
                let parent_game = find_game_by_id(connection, parent_id).await;
                if let Some(bios_id) = parent_game.bios_id {
                    game_ids.push(bios_id);
                }
            }
            let roms =
                find_rom_by_size_and_crc_and_game_ids(connection, rom_xml.size, crc, &game_ids)
                    .await;
            if let Some(rom) = roms.first() {
                rom_parent_bios = rom.bios;
                rom_parent_id = Some(rom.id);
            } else {
                print_warning(
                    progress_bar,
                    &format!(
                        "ROM \"{}\" not found in game \"{}\" parent/bios, please fix your DAT file",
                        rom_xml.name, game.name
                    ),
                );
            }
        }
        match find_rom_by_name_and_game_id(connection, &rom_xml.name, game_id).await {
            Some(rom) => {
                update_rom_from_xml(
                    connection,
                    rom.id,
                    rom_xml,
                    bios || rom_parent_bios,
                    disk,
                    game_id,
                    rom_parent_id,
                    is_original(&rom_xml.name, disk),
                )
                .await;
                if (rom_xml.size != rom.size
                    || rom_xml.crc.is_some()
                        && rom_xml.crc.as_ref().unwrap() != rom.crc.as_ref().unwrap())
                    && let Some(romfile_id) = rom.romfile_id
                {
                    orphan_romfile_ids.push(romfile_id);
                    update_rom_romfile(connection, rom.id, None).await;
                }
                rom.id
            }
            None => {
                create_rom_from_xml(
                    connection,
                    rom_xml,
                    bios || rom_parent_bios,
                    disk,
                    game_id,
                    rom_parent_id,
                    is_original(&rom_xml.name, disk),
                )
                .await
            }
        };
    }
    Ok(orphan_romfile_ids)
}

/// Deletes the games the DAT no longer lists, returning their ROMs. Custom games are kept: the
/// user added them to fill a gap in the DAT, and an update must not delete what the DAT never
/// listed. One goes only when the update introduces, under a name the system doesn't have, a
/// game with the same ROM set: the official game takes the custom one's place, and its files are
/// re-matched as the orphans of an update always are. A supplement deletes only those renamed
/// custom games, never an official one: it lists what to add, and a game it renames is the same
/// ROMs under its new name. Each custom game deleted so comes back as a `Replacement`, for
/// `finish_replacements` once the DAT's games are in.
async fn delete_old_games<'a>(
    connection: &mut SqliteConnection,
    games_xml: &'a [GameXml],
    system_id: i64,
    supplement: bool,
) -> (Vec<Rom>, Vec<Replacement<'a>>) {
    let mut deleted_roms: Vec<Rom> = vec![];
    let mut replacements: Vec<Replacement> = vec![];
    let games: Vec<Game> = find_games_by_system_id(connection, system_id).await;
    let game_names_xml: HashSet<&String> =
        games_xml.iter().map(|game_xml| &game_xml.name).collect();
    let game_names: HashSet<&String> = games.iter().map(|game| &game.name).collect();
    let introduced: Vec<(Vec<RomSignature>, &GameXml)> = games_xml
        .iter()
        .filter(|game_xml| !game_names.contains(&game_xml.name))
        .filter_map(|game_xml| {
            let signature = game_signature(
                game_xml
                    .roms
                    .iter()
                    .chain(game_xml.disks.iter())
                    // nodump ROMs never make it to the database either
                    .filter(|rom_xml| rom_xml.status.as_deref() != Some("nodump"))
                    .map(|rom_xml| {
                        rom_signature(
                            rom_xml.sha1.as_ref(),
                            rom_xml.md5.as_ref(),
                            rom_xml.crc.as_ref(),
                            rom_xml.size,
                        )
                    })
                    .collect(),
            );
            signature.map(|signature| (signature, game_xml))
        })
        .collect();
    for game in games
        .iter()
        .filter(|game| !game_names_xml.contains(&&game.name))
    {
        if supplement && !game.custom {
            continue;
        }
        let mut roms = find_roms_by_game_id_no_parents(connection, game.id).await;
        if game.custom {
            let signature = game_signature(
                roms.iter()
                    .map(|rom| {
                        rom_signature(
                            rom.sha1.as_ref(),
                            rom.md5.as_ref(),
                            rom.crc.as_ref(),
                            rom.size,
                        )
                    })
                    .collect(),
            );
            let Some((_, game_xml)) = introduced
                .iter()
                .find(|(introduced, _)| signature.as_ref() == Some(introduced))
            else {
                continue;
            };
            // deleting the ROMs deletes their patches, which the replacement takes back
            let mut patches = vec![];
            for rom in &roms {
                let signature = rom_signature(
                    rom.sha1.as_ref(),
                    rom.md5.as_ref(),
                    rom.crc.as_ref(),
                    rom.size,
                );
                for patch in find_patches_by_rom_id(connection, rom.id).await {
                    patches.push((signature.clone(), patch));
                }
            }
            replacements.push(Replacement {
                old_name: game.name.clone(),
                game_xml,
                patches,
            });
        }
        deleted_roms.append(&mut roms);
        detach_custom_children(connection, game.id).await;
        delete_game_by_name_and_system_id(connection, &game.name, system_id).await;
    }
    (deleted_roms, replacements)
}

/// A custom game deleted for a game the DAT introduces with the same ROM set, and the patches
/// its ROMs had, each with its ROM's signature.
struct Replacement<'a> {
    old_name: String,
    game_xml: &'a GameXml,
    patches: Vec<(Option<RomSignature>, super::model::Patch)>,
}

/// Refuses the import when a game that replaces a custom one was skipped, a parent it names
/// missing say: the custom game is gone, and its files would go to the trash with nothing to
/// match. Otherwise gives the replacement's ROMs the patches the custom game's had.
async fn finish_replacements(
    connection: &mut SqliteConnection,
    system_id: i64,
    replacements: &[Replacement<'_>],
) -> Result<()> {
    for replacement in replacements {
        let game = find_game_by_name_and_bios_and_system_id(
            connection,
            &replacement.game_xml.name,
            replacement.game_xml.isbios,
            system_id,
        )
        .await
        .with_context(|| {
            format!(
                "Game \"{}\" replaces custom game \"{}\" but was skipped, check your DAT file",
                replacement.game_xml.name, replacement.old_name
            )
        })?;
        let roms = find_roms_by_game_id_no_parents(connection, game.id).await;
        for (signature, patch) in &replacement.patches {
            let Some(rom) = roms.iter().find(|rom| {
                &rom_signature(
                    rom.sha1.as_ref(),
                    rom.md5.as_ref(),
                    rom.crc.as_ref(),
                    rom.size,
                ) == signature
            }) else {
                continue;
            };
            // two custom games of one ROM set may both have brought it
            if find_patches_by_rom_id(connection, rom.id)
                .await
                .iter()
                .any(|existing| existing.name == patch.name)
            {
                continue;
            }
            create_patch(
                connection,
                &patch.name,
                patch.index,
                rom.id,
                patch.romfile_id,
            )
            .await;
        }
    }
    Ok(())
}

/// A ROM's kind of hash, the hash and the size.
type RomSignature = (u8, String, i64);

/// A ROM's strongest hash and its size: SHA1 when it has one, MD5 else, CRC else. The kind of
/// hash is part of the signature: two games that give a different kind for the same ROM merely
/// fail to disagree about it, they do not describe the same content.
fn rom_signature(
    sha1: Option<&String>,
    md5: Option<&String>,
    crc: Option<&String>,
    size: i64,
) -> Option<RomSignature> {
    let (kind, hash) = match (sha1, md5, crc) {
        (Some(sha1), _, _) => (0, sha1),
        (None, Some(md5), _) => (1, md5),
        (None, None, Some(crc)) => (2, crc),
        (None, None, None) => return None,
    };
    Some((kind, hash.to_lowercase(), size))
}

/// A game's ROM set: its ROM signatures in order, so two games' sets compare whatever order
/// they came in. None when a ROM has no hash at all, or when there is no ROM: such a game is no
/// other game's double, whatever else they share.
fn game_signature(mut signatures: Vec<Option<RomSignature>>) -> Option<Vec<RomSignature>> {
    if signatures.is_empty() || signatures.iter().any(Option::is_none) {
        return None;
    }
    let mut signatures: Vec<RomSignature> = signatures.drain(..).flatten().collect();
    signatures.sort();
    Some(signatures)
}

/// Deletes the ROMs of a game the DAT no longer lists, returning them
async fn delete_old_roms(
    connection: &mut SqliteConnection,
    roms_xml: &[&RomXml],
    game_id: i64,
) -> Vec<Rom> {
    let mut deleted_roms: Vec<Rom> = vec![];
    for rom in find_roms_by_game_id_no_parents(connection, game_id).await {
        if !roms_xml.iter().any(|rom_xml| rom_xml.name == rom.name) {
            delete_rom_by_name_and_game_id(connection, &rom.name, game_id).await;
            deleted_roms.push(rom);
        }
    }
    deleted_roms
}

/// Reimports the ROM files an update left without a ROM. `deleted_roms` are the ROMs it deleted,
/// whose names a cue sheet among those files may give, and `gdi_romfile_ids` the files GDI sets
/// had before it.
pub async fn reimport_orphan_romfiles(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system_id: i64,
    orphan_romfile_ids: Vec<i64>,
    deleted_roms: &[Rom],
    gdi_romfile_ids: &[i64],
) -> Result<()> {
    let system = find_system_by_id(connection, system_id).await;
    let header = find_header_by_system_id(connection, system_id).await;
    let mut deleted_roms_by_name: HashMap<&str, Vec<&Rom>> = HashMap::new();
    for rom in deleted_roms {
        deleted_roms_by_name
            .entry(rom.name.as_str())
            .or_default()
            .push(rom);
    }
    let gdi_romfile_ids: HashSet<&i64> = gdi_romfile_ids.iter().collect();
    let has_gdi = orphan_romfile_ids
        .iter()
        .any(|romfile_id| gdi_romfile_ids.contains(romfile_id));
    // the canonical paths of the files no other may replace: a GDI set's, until its turn has
    // come, and those left in place because theirs is taken
    let mut waiting: HashSet<PathBuf> = HashSet::new();
    // an archive may be extracted onto a file that waits: when GDI sets are among the files, the
    // archives come last, once the others have left the places they can leave
    let mut archive_ids = vec![];
    let mut other_ids = vec![];
    for romfile_id in orphan_romfile_ids {
        if has_gdi {
            let path = find_romfile_by_id(connection, romfile_id)
                .await
                .as_common(connection)
                .await?
                .path;
            if gdi_romfile_ids.contains(&romfile_id)
                && let Ok(path) = fs::canonicalize(&path).await
            {
                waiting.insert(path);
            }
            if is_archive(&path).await {
                archive_ids.push(romfile_id);
                continue;
            }
        }
        other_ids.push(romfile_id);
    }
    // every reimported file leaves its directory, for its game's new place or the trash, but one
    // whose new place is taken
    let mut left_directories: HashSet<PathBuf> = HashSet::new();
    for romfile_ids in [other_ids, archive_ids] {
        let mut tried = 0;
        let mut blocked: Vec<(CommonRomfile, PathBuf)> = vec![];
        for romfile_id in romfile_ids {
            let romfile = find_romfile_by_id(connection, romfile_id)
                .await
                .as_common(connection)
                .await?;
            delete_romfile_by_id(connection, romfile_id).await;
            if romfile.path.is_file() {
                if let Some(directory) = romfile.path.parent() {
                    left_directories.insert(directory.to_path_buf());
                }
                tried += 1;
                if let Some(taken_path) = reimport_orphan_romfile(
                    connection,
                    progress_bar,
                    &system,
                    &header,
                    &romfile,
                    &deleted_roms_by_name,
                    &mut waiting,
                )
                .await?
                {
                    blocked.push((romfile, taken_path));
                }
            }
        }
        // another orphan may have had a blocked file's place and have left it since: each pass
        // that settles some of them may free the place of others
        while !blocked.is_empty() && blocked.len() < tried {
            tried = blocked.len();
            let mut still_blocked = vec![];
            for (romfile, _) in blocked {
                // deleted since, or replaced by a renamed cue sheet, which is imported and no
                // orphan
                if !romfile.path.is_file()
                    || find_romfile_by_file(connection, Some(system_id), &romfile.path)
                        .await?
                        .is_some()
                {
                    continue;
                }
                if let Some(taken_path) = reimport_orphan_romfile(
                    connection,
                    progress_bar,
                    &system,
                    &header,
                    &romfile,
                    &deleted_roms_by_name,
                    &mut waiting,
                )
                .await?
                {
                    still_blocked.push((romfile, taken_path));
                }
            }
            blocked = still_blocked;
        }
        // they are left without a romfile, so that import-roms adds them once their place is
        // free: it skips a file that has one, and `purge-roms --orphan` would delete it
        for (romfile, taken_path) in &blocked {
            print_warning(
                progress_bar,
                &format!(
                    "Target file \"{}\" already exists, leaving \"{}\" where it is",
                    taken_path.display(),
                    romfile
                ),
            );
        }
    }
    if !left_directories.is_empty() {
        let kept_directories = get_kept_directories(connection).await?;
        // Only cosmetic: a directory that cannot be deleted must not undo the moves above
        for directory in &left_directories {
            if let Err(err) = remove_empty_directories(directory, &kept_directories).await {
                print_warning(progress_bar, &format!("{:#}", err));
            }
        }
    }
    Ok(())
}

async fn is_archive(path: &Path) -> bool {
    matches!(
        get_mimetype(&path).await,
        Ok(Some(mimetype)) if ARCHIVE_EXTENSIONS.contains(&mimetype.extension())
    )
}

/// Reimports a file an update left without a ROM, or trashes it when it matches none. Returns
/// the path of its new place when another file has it: the file is then left where it is, among
/// the `waiting` ones.
async fn reimport_orphan_romfile(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    header: &Option<Header>,
    romfile: &CommonRomfile,
    deleted_roms_by_name: &HashMap<&str, Vec<&Rom>>,
    waiting: &mut HashSet<PathBuf>,
) -> Result<Option<PathBuf>> {
    let canonical_path = fs::canonicalize(&romfile.path)
        .await
        .with_context(|| format!("Failed to resolve \"{}\"", romfile))?;
    waiting.remove(&canonical_path);
    let import = import_orphan_rom(
        connection,
        progress_bar,
        system,
        header,
        &romfile.path,
        waiting,
    )
    .await?;
    let (_, game_ids) = match import {
        RomImport::Done(ids) => ids,
        RomImport::PlaceTaken(path) => {
            waiting.insert(canonical_path);
            return Ok(Some(path));
        }
    };
    if game_ids.is_empty() {
        let is_cue = romfile
            .path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(CUE_EXTENSION));
        if is_cue
            && import_renamed_cue(
                connection,
                progress_bar,
                system,
                header,
                &romfile.path,
                deleted_roms_by_name,
            )
            .await?
        {
            // the renamed copy took its place, so a file left behind is only a stale copy
            if let Err(err) = romfile.delete(progress_bar, false).await {
                print_warning(progress_bar, &format!("{:#}", err));
            }
        } else {
            let new_path = get_trash_path(connection, Some(system), &romfile.path).await?;
            romfile
                .rename(progress_bar, &new_path, false)
                .await?
                .create(
                    connection,
                    progress_bar,
                    RomfileType::Romfile,
                    Some(system.id),
                )
                .await?;
        }
    }
    Ok(None)
}

/// Imports a cue sheet that an update renamed along with the files it names, as Redump renames a
/// game and its tracks together: each name it gives of a ROM the update deleted becomes the name
/// of the ROM with the same size and hashes, all of them in one game, and the renamed copy is
/// imported like any file, so it is kept only when the update lists it. Returns whether it was.
async fn import_renamed_cue(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    header: &Option<Header>,
    path: &Path,
    deleted_roms_by_name: &HashMap<&str, Vec<&Rom>>,
) -> Result<bool> {
    let cue = fs::read(path)
        .await
        .with_context(|| format!("Failed to read \"{}\"", path.display()))?;

    // the ROMs with the hashes of each deleted ROM the cue sheet names
    let mut renamed_roms: Vec<(&str, Vec<Rom>)> = vec![];
    for name in get_cue_file_names(&cue) {
        if renamed_roms
            .iter()
            .any(|(renamed_name, _)| *renamed_name == name)
        {
            continue;
        }
        let mut roms: Vec<Rom> = vec![];
        for deleted_rom in deleted_roms_by_name.get(name).into_iter().flatten() {
            roms.append(&mut find_roms_by_size_and_hash(connection, deleted_rom, system.id).await);
        }
        if !roms.is_empty() {
            roms.sort_by(|a, b| a.name.cmp(&b.name));
            roms.dedup_by_key(|rom| rom.id);
            renamed_roms.push((name, roms));
        }
    }

    // the tracks must all belong to one game, so a track several games share, such as a common
    // audio track, counts for that one
    let shared_game_ids = renamed_roms
        .iter()
        .map(|(_, roms)| roms.iter().map(|rom| rom.game_id).collect::<HashSet<i64>>())
        .reduce(|game_ids, other_game_ids| &game_ids & &other_game_ids)
        .unwrap_or_default();
    let game_id = match shared_game_ids.iter().next() {
        Some(game_id) if shared_game_ids.len() == 1 => *game_id,
        _ => return Ok(false),
    };

    // identical files in that game are paired in name order
    let mut new_names: HashMap<&str, String> = HashMap::new();
    let mut paired_rom_ids: HashSet<i64> = HashSet::new();
    for (name, roms) in renamed_roms {
        if let Some(rom) = roms
            .into_iter()
            .find(|rom| rom.game_id == game_id && !paired_rom_ids.contains(&rom.id))
        {
            paired_rom_ids.insert(rom.id);
            if rom.name != name {
                new_names.insert(name, rom.name);
            }
        }
    }
    if new_names.is_empty() {
        return Ok(false);
    }

    print_info(progress_bar, "Renaming the files it names");
    let tmp_directory = create_tmp_directory(connection).await?;
    let renamed_path = tmp_directory
        .path()
        .join(path.file_name().context("Cue sheet has no file name")?);
    fs::write(&renamed_path, rename_cue_files(&cue, &new_names))
        .await
        .with_context(|| format!("Failed to write \"{}\"", renamed_path.display()))?;
    let (_, game_ids) = import_rom(
        connection,
        progress_bar,
        &Some(system),
        header,
        &renamed_path,
        false,
        false,
        false,
        UnattendedMode::Skip,
        false,
    )
    .await?;
    Ok(!game_ids.is_empty())
}

/// The ROMs of a system with a ROM's size and strongest hash
async fn find_roms_by_size_and_hash(
    connection: &mut SqliteConnection,
    rom: &Rom,
    system_id: i64,
) -> Vec<Rom> {
    let Ok(size) = u64::try_from(rom.size) else {
        return vec![];
    };
    let (mut roms, mut roms_without_romfile) = if let Some(sha1) = &rom.sha1 {
        (
            find_roms_with_romfile_by_size_and_sha1_and_system_id(
                connection, rom.size, sha1, system_id,
            )
            .await,
            find_roms_without_romfile_by_size_and_sha1_and_system_id(
                connection, size, sha1, system_id,
            )
            .await,
        )
    } else if let Some(md5) = &rom.md5 {
        (
            find_roms_with_romfile_by_size_and_md5_and_system_id(
                connection, rom.size, md5, system_id,
            )
            .await,
            find_roms_without_romfile_by_size_and_md5_and_system_id(
                connection, size, md5, system_id,
            )
            .await,
        )
    } else if let Some(crc) = &rom.crc {
        (
            find_roms_with_romfile_by_size_and_crc_and_system_id(
                connection, rom.size, crc, system_id,
            )
            .await,
            find_roms_without_romfile_by_size_and_crc_and_system_id(
                connection, size, crc, system_id,
            )
            .await,
        )
    } else {
        (vec![], vec![])
    };
    roms.append(&mut roms_without_romfile);
    roms
}

/// Where the file name a cue sheet line's FILE command gives sits, between its quotes
fn get_cue_file_name_range(line: &[u8]) -> Option<Range<usize>> {
    let start = line.iter().position(|byte| !byte.is_ascii_whitespace())?;
    if !line.get(start..start + 4)?.eq_ignore_ascii_case(b"FILE") {
        return None;
    }
    let after_command = start + 4;
    let open = after_command
        + line[after_command..]
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())?;
    if open == after_command || line[open] != b'"' {
        return None;
    }
    let close = open + 1 + line[open + 1..].iter().position(|&byte| byte == b'"')?;
    Some(open + 1..close)
}

/// The file names a cue sheet's FILE commands give, in order
fn get_cue_file_names(cue: &[u8]) -> Vec<&str> {
    cue.split_inclusive(|&byte| byte == b'\n')
        .filter_map(|line| {
            get_cue_file_name_range(line).and_then(|range| str::from_utf8(&line[range]).ok())
        })
        .collect()
}

/// A cue sheet with the file names its FILE commands give renamed, and every other byte kept
fn rename_cue_files(cue: &[u8], new_names: &HashMap<&str, String>) -> Vec<u8> {
    let mut renamed: Vec<u8> = Vec::with_capacity(cue.len());
    for line in cue.split_inclusive(|&byte| byte == b'\n') {
        let renamed_range = get_cue_file_name_range(line).and_then(|range| {
            let new_name = new_names.get(str::from_utf8(&line[range.clone()]).ok()?)?;
            Some((range, new_name))
        });
        match renamed_range {
            Some((range, new_name)) => {
                renamed.extend_from_slice(&line[..range.start]);
                renamed.extend_from_slice(new_name.as_bytes());
                renamed.extend_from_slice(&line[range.end..]);
            }
            None => renamed.extend_from_slice(line),
        }
    }
    renamed
}

#[cfg(feature = "server")]
pub enum ImportDatResult {
    Imported(ImportSummary),
    UpToDate(String),
    Skipped,
}

#[cfg(feature = "server")]
pub async fn process_dat_upload(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    file_path: &PathBuf,
    update: bool,
    arcade: bool,
    into: Option<&str>,
) -> Vec<Result<ImportDatResult>> {
    let mut results = vec![];

    let is_zip = file_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(ZIP_EXTENSION));

    if is_zip {
        let tmp_dir = match create_tmp_directory(connection).await {
            Ok(d) => d,
            Err(e) => {
                results.push(Err(e));
                return results;
            }
        };
        let mut reader = match get_reader_sync(file_path) {
            Ok(r) => r,
            Err(e) => {
                results.push(Err(e));
                return results;
            }
        };
        let mut zip_archive = match ZipArchive::new(&mut reader) {
            Ok(a) => a,
            Err(e) => {
                results.push(Err(anyhow!(e).context("Failed to read ZIP")));
                return results;
            }
        };
        if let Err(e) = zip_archive.extract(tmp_dir.path()) {
            results.push(Err(anyhow!(e).context("Failed to extract ZIP")));
            return results;
        }
        let mut dat_paths: Vec<PathBuf> = WalkDir::new(tmp_dir.path())
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path().is_file()
                    && e.path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case(DAT_EXTENSION))
            })
            .map(|e| e.path().to_path_buf())
            .collect();
        dat_paths.sort();
        for dat_path in dat_paths {
            results.push(
                process_single_dat(connection, progress_bar, &dat_path, update, arcade, into).await,
            );
        }
    } else {
        results.push(
            process_single_dat(connection, progress_bar, file_path, update, arcade, into).await,
        );
    }
    results.retain(|r| !matches!(r, Ok(ImportDatResult::Skipped)));

    results
}

#[cfg(feature = "server")]
async fn process_single_dat(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    dat_path: &PathBuf,
    update: bool,
    arcade: bool,
    into: Option<&str>,
) -> Result<ImportDatResult> {
    if let Some(into) = into {
        // A supplement's header describes the DAT, not the system: parse it for the games, and
        // nothing else.
        let (datfile_xml, _) = parse_dat(progress_bar, dat_path, true).await?;
        return import_dat_into(connection, progress_bar, &datfile_xml, into)
            .await
            .map(ImportDatResult::Imported);
    }
    let (datfile_xml, detector_xml) = parse_dat(progress_bar, dat_path, false).await?;
    if update
        && find_system_by_name(connection, &datfile_xml.system.name)
            .await
            .is_none()
    {
        return Ok(ImportDatResult::Skipped);
    }
    import_dat(
        connection,
        progress_bar,
        &datfile_xml,
        &detector_xml,
        None,
        None,
        false,
        arcade,
    )
    .await
    .map(|opt| match opt {
        Some(summary) => ImportDatResult::Imported(summary),
        None => ImportDatResult::UpToDate(datfile_xml.system.name.clone()),
    })
}

#[cfg(test)]
mod tests;
