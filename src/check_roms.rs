use super::archive::{
    AsArchive, ZipEntryHash, crc_matches, entry_matches, hash_zip_entries_by_names,
    parse_archive_entries, resolve_rom_entry, rom_matches_hashes,
};
use super::common::*;
use super::config::*;
use super::database::*;
use super::mimetype::*;
use super::model::*;
use super::nsz::AsNsz;
use super::ore::{AsOre, check_store, system_store};
use super::progress::*;
use super::prompt::*;
use super::psv::AsPsv;
use super::rvz::AsRvz;
use super::transcode::romfile_as_chd;
use super::util::*;
use super::wux::{AsWua, AsWux};
use super::xso::AsXso;
use anyhow::{Result, anyhow, bail};
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::collections::{HashMap, HashSet};

pub fn subcommand() -> Command {
    Command::new("check-roms")
        .about("Check ROM files' integrity")
        .arg(
            Arg::new("ALL")
                .short('a')
                .long("all")
                .help("Check all systems")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("GAME")
                .short('g')
                .long("game")
                .help("Select games by name")
                .required(false)
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("SIZE")
                .long("size")
                .help("Recalculate ROM file sizes")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("SYSTEM")
                .short('s')
                .long("system")
                .help("Select systems by name")
                .required(false)
                .action(ArgAction::Append),
        )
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
    // A directory shared by systems holds one store, checked once
    let mut checked_stores = HashSet::new();
    for system in systems {
        print_header(progress_bar, &format!("Checking \"{}\"", system.name));
        // its rows would resolve where its files are not, and be trashed
        if let Some(directory) = unreachable_rom_directory(connection, system.id).await {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" is not a directory, skipping \"{}\"",
                    directory, system.name
                ),
            );
            print_separator(progress_bar);
            continue;
        }
        let games = select_games(connection, matches, system.id).await?;

        if games.is_empty() {
            print_no_matching_games(connection, progress_bar, matches, system.id).await;
            continue;
        }
        check_system(
            connection,
            progress_bar,
            &system,
            games,
            matches.get_flag("SIZE"),
        )
        .await?;
        // The store its thin OREs share, whole, its parity repairing it
        let store = system_store(connection, &system).await?;
        if store.is_dir() && checked_stores.insert(store.clone()) {
            check_store(progress_bar, &store).await?;
        }
        print_separator(progress_bar);
    }
    Ok(())
}

async fn check_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    games: Vec<Game>,
    size: bool,
) -> Result<()> {
    let roms = find_original_roms_with_romfile_by_game_ids(
        connection,
        &games.iter().map(|game| game.id).collect::<Vec<i64>>(),
    )
    .await;
    let romfiles = find_romfiles_by_ids(
        connection,
        roms.iter()
            .map(|rom| rom.romfile_id.unwrap())
            .collect::<Vec<i64>>()
            .as_slice(),
    )
    .await;
    let mut roms_by_romfile_id: HashMap<i64, Vec<&Rom>> = HashMap::new();
    roms.iter().for_each(|rom| {
        let group = roms_by_romfile_id
            .entry(rom.romfile_id.unwrap())
            .or_default();
        group.push(rom);
    });
    let games_by_id: HashMap<i64, &Game> = games.iter().map(|game| (game.id, game)).collect();
    let header = find_header_by_system_id(connection, system.id).await;

    let mut transaction = begin_transaction(connection).await;

    let mut errors = 0;
    let mut trashed = 0;

    for romfile in &romfiles {
        let romfile_path = romfile.as_common(&mut transaction).await?.path;
        // a NUS title's contents are named by their bare ID
        let romfile_extension = romfile_path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_lowercase();
        let romfile_extension = romfile_extension.as_str();
        let romfile_roms = roms_by_romfile_id.remove(&romfile.id).unwrap();

        print_subheader(
            progress_bar,
            &format!(
                "Processing \"{}\"",
                romfile_path.file_name().unwrap().to_str().unwrap()
            ),
        );

        let result = if ARCHIVE_EXTENSIONS.contains(&romfile_extension) {
            check_archive(
                &mut transaction,
                progress_bar,
                system,
                &games_by_id,
                &header,
                romfile,
                romfile_roms,
            )
            .await
        } else if CHD_EXTENSION == romfile_extension {
            let chd_romfile = romfile_as_chd(&mut transaction, romfile).await?;
            chd_romfile
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else if CSO_EXTENSION == romfile_extension {
            romfile
                .as_common(&mut transaction)
                .await?
                .as_xso()
                .await?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else if NSZ_EXTENSION == romfile_extension {
            romfile
                .as_common(&mut transaction)
                .await?
                .as_nsz()?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else if ORE_EXTENSION == romfile_extension {
            romfile
                .as_common(&mut transaction)
                .await?
                .as_ore()?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else if RVZ_EXTENSION == romfile_extension {
            romfile
                .as_common(&mut transaction)
                .await?
                .as_rvz()?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else if WUA_EXTENSION == romfile_extension {
            // a lossless WUA rebuilds its disc; any other is checked as it is
            let common = romfile.as_common(&mut transaction).await?;
            match common.clone().as_wua() {
                Ok(wua_romfile) => {
                    wua_romfile
                        .check(&mut transaction, progress_bar, &header, &romfile_roms)
                        .await
                }
                Err(_) => {
                    common
                        .check(&mut transaction, progress_bar, &header, &romfile_roms)
                        .await
                }
            }
        } else if PSV_EXTENSION == romfile_extension || VCI_EXTENSION == romfile_extension {
            // a card's image behind a PSV or VCI header; a BlackFin dump is
            // checked as it is
            let common = romfile.as_common(&mut transaction).await?;
            match common.clone().as_psv() {
                Ok(psv_romfile) => {
                    psv_romfile
                        .check(&mut transaction, progress_bar, &header, &romfile_roms)
                        .await
                }
                Err(_) => {
                    common
                        .check(&mut transaction, progress_bar, &header, &romfile_roms)
                        .await
                }
            }
        } else if WUX_EXTENSION == romfile_extension {
            romfile
                .as_common(&mut transaction)
                .await?
                .as_wux()?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else if ZSO_EXTENSION == romfile_extension {
            romfile
                .as_common(&mut transaction)
                .await?
                .as_xso()
                .await?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        } else {
            romfile
                .as_common(&mut transaction)
                .await?
                .check(&mut transaction, progress_bar, &header, &romfile_roms)
                .await
        };

        if result.is_err() {
            errors += 1;
            print_error(
                progress_bar,
                &format!(
                    "Integrity check failed for \"{}\"",
                    romfile_path.file_name().unwrap().to_str().unwrap()
                ),
            );
            if move_to_trash(&mut transaction, progress_bar, system, romfile).await? {
                trashed += 1;
            }
        } else {
            print_success(
                progress_bar,
                &format!(
                    "\"{}\" OK",
                    romfile_path.file_name().unwrap().to_str().unwrap()
                ),
            );
            if size {
                romfile
                    .as_common(&mut transaction)
                    .await?
                    .update(&mut transaction, progress_bar, romfile.id)
                    .await?;
            }
        }
    }

    let checked = romfiles.len();
    let passed = checked - errors;
    if errors > 0 {
        let message = if trashed == errors {
            format!(
                "{}/{} files passed, {} moved to trash",
                passed, checked, trashed
            )
        } else {
            format!(
                "{}/{} files passed, {} failed ({} moved to trash)",
                passed, checked, errors, trashed
            )
        };
        print_warning(progress_bar, &message);
        if trashed > 0 {
            compute_system_completion(&mut transaction, progress_bar, system).await?;
        }
    } else {
        print_success(
            progress_bar,
            &format!("All {} files passed integrity check", checked),
        );
    }

    commit_transaction(transaction).await;

    Ok(())
}

async fn check_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    games_by_id: &HashMap<i64, &Game>,
    header: &Option<Header>,
    romfile: &Romfile,
    roms: Vec<&Rom>,
) -> Result<()> {
    let romfile_path = romfile.as_common(connection).await?.path;
    let is_zip = romfile_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(ZIP_EXTENSION));

    // For unheadered arcade ZIPs, resolve each checked ROM with game+hash
    // disambiguation and stream-verify only the matched members (zero temp
    // files, safe for read-only libraries and -g single-game checks).
    if system.arcade && header.is_none() && is_zip {
        let entries = parse_archive_entries(&romfile_path).await?;
        let mut resolved_by_rom_id: HashMap<i64, String> = HashMap::with_capacity(roms.len());
        let mut matched_entry_set: HashSet<String> = HashSet::new();
        let mut matched_entry_names: Vec<String> = Vec::new();

        for rom in &roms {
            let game_name = games_by_id.get(&rom.game_id).map(|game| game.name.as_str());
            let (entry_name, _, _) =
                resolve_rom_entry(&romfile_path, &entries, rom, game_name).await?;
            if matched_entry_set.insert(entry_name.clone()) {
                matched_entry_names.push(entry_name.clone());
            }
            resolved_by_rom_id.insert(rom.id, entry_name);
        }

        let hashed = hash_zip_entries_by_names(&romfile_path, &matched_entry_names).await?;
        let hashed_by_name: HashMap<&str, &ZipEntryHash> =
            hashed.iter().map(|h| (h.path.as_str(), h)).collect();

        for rom in &roms {
            let entry_name = &resolved_by_rom_id[&rom.id];
            let entry_hash = hashed_by_name.get(entry_name.as_str()).ok_or_else(|| {
                anyhow!(
                    "Failed to hash \"{}\" in \"{}\"",
                    entry_name,
                    romfile_path.display()
                )
            })?;
            if !rom_matches_hashes(
                rom,
                entry_hash.size,
                &entry_hash.crc,
                Some(&entry_hash.md5),
                Some(&entry_hash.sha1),
            ) {
                bail!(
                    "Hash or size mismatch for \"{}\" in \"{}\"",
                    rom.name,
                    romfile_path.display()
                );
            }
        }

        let unclaimed: Vec<&(String, u64, String)> = entries
            .iter()
            .filter(|(path, _, _)| !matched_entry_set.contains(path))
            .collect();
        if !unclaimed.is_empty() {
            let all_linked_roms = find_roms_by_romfile_id(connection, romfile.id).await;
            for (entry_path, entry_size, entry_crc) in unclaimed {
                let claimed_by_other_linked_rom = all_linked_roms.iter().any(|r| {
                    entry_matches(entry_path, &r.name)
                        && (r.size < 0 || *entry_size == r.size as u64)
                        && (r.crc.is_none() || crc_matches(r, entry_crc))
                });
                if !claimed_by_other_linked_rom {
                    print_warning(
                        progress_bar,
                        &format!(
                            "Unregistered archive member \"{}\" in \"{}\"",
                            entry_path,
                            romfile_path.display()
                        ),
                    );
                }
            }
        }

        return Ok(());
    }

    let archive_romfiles = romfile
        .as_common(connection)
        .await?
        .as_archive(progress_bar, None)
        .await?;
    // In a merged arcade set one entry can back several clones' identical ROMs.
    let mut unchecked: HashSet<i64> = roms.iter().map(|rom| rom.id).collect();
    for archive_romfile in archive_romfiles {
        let mut matching: Vec<&Rom> = roms
            .iter()
            .copied()
            .filter(|rom| entry_matches(&archive_romfile.path, &rom.name))
            .collect();
        if matching
            .iter()
            .any(|rom| crc_matches(rom, &archive_romfile.crc))
        {
            matching.retain(|rom| crc_matches(rom, &archive_romfile.crc));
        } else if matching.len() > 1 {
            bail!(
                "\"{}\" matches several ROMs by name and none by CRC",
                archive_romfile.path
            );
        }
        let rom = matching
            .first()
            .ok_or_else(|| anyhow!("file not found in DB {}", archive_romfile.path))?;
        archive_romfile
            .check(connection, progress_bar, header, &[rom])
            .await?;
        matching.iter().for_each(|rom| {
            unchecked.remove(&rom.id);
        });
    }
    if !unchecked.is_empty() {
        bail!("Archive contains a different number of ROM files");
    }
    Ok(())
}

fn is_read_only_error(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io_err| {
                matches!(
                    io_err.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
                )
            })
    })
}

async fn move_to_trash(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    romfile: &Romfile,
) -> Result<bool> {
    let common_romfile = romfile.as_common(connection).await?;
    let move_result = async {
        let new_path = get_trash_path(connection, Some(system), &common_romfile.path).await?;
        common_romfile
            .rename(progress_bar, &new_path, false)
            .await?
            .update(connection, progress_bar, romfile.id)
            .await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;

    match move_result {
        Ok(()) => Ok(true),
        Err(err) if is_read_only_error(&err) => {
            print_warning(
                progress_bar,
                &format!(
                    "Could not move \"{}\" to trash (read-only), leaving in place",
                    common_romfile.path.display()
                ),
            );
            Ok(false)
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests;
