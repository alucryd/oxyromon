use super::archive::{
    ArchiveHashCache, AsArchive, crc_matches, entry_matches, hash_archive_entry,
    parse_archive_entries, resolve_rom_entry_cached,
};
use super::chd::{AsChd, ChdRomfile};
use super::cia::AsCia;
use super::common::*;
use super::config::*;
use super::database::*;
use super::mimetype::*;
use super::model::*;
use super::nsz::AsNsz;
use super::nup::AsNup;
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
use indexmap::IndexMap;
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;

pub(crate) mod report;
use report::{Report, Status};

pub fn subcommand() -> Command {
    Command::new("check-roms")
        .about("Check ROM files' integrity, moving corrupt ones to Trash and repairing ORE stores")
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
            Arg::new("REPORT_ONLY")
                .short('r')
                .long("report-only")
                .help("Only report: leave files, stores and the database as they are")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("SIZE")
                .long("size")
                .help("Recalculate ROM file sizes")
                .required(false)
                .conflicts_with("REPORT_ONLY")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("STRICT")
                .long("strict")
                .help("Exit with an error unless every file is verified: none corrupt, missing or skipped")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("SYSTEM")
                .short('s')
                .long("system")
                .help(super::SYSTEM_HELP)
                .required(false)
                .action(ArgAction::Append),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let report = check(connection, matches, progress_bar).await?;
    report.print(progress_bar);
    let errors: Vec<&str> = report
        .errors()
        .map(|finding| finding.reason.as_str())
        .collect();
    if !errors.is_empty() {
        bail!("{}", errors.join("\n"));
    }
    if matches.get_flag("STRICT")
        && let Some(error) = report.strict_error()
    {
        bail!(error);
    }
    Ok(())
}

/// Check as asked, and tell what became of each file.
pub(crate) async fn check(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<Report> {
    let mut report = Report {
        report_only: matches.get_flag("REPORT_ONLY"),
        ..Report::default()
    };
    let systems = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => resolve_systems_by_name_like(connection, system_names).await?,
        None => prompt_for_systems(connection, None, false, false, matches.get_flag("ALL")).await?,
    };
    // A directory shared by systems holds one store, checked once
    let mut checked_stores = HashSet::new();
    for system in systems {
        print_header(progress_bar, &format!("Checking \"{}\"", system.name));
        // its files are away, not missing, unless its directory is a new one, and they
        // are all still under the global directory, where a sort has yet to move them from
        if let Some(directory) = unreachable_rom_directory(connection, Some(system.id)).await
            && !(directory.is_dir() && has_all_romfiles(connection, &system).await)
        {
            let reason = format!(
                "\"{}\" is missing or empty, as when its disk is not mounted, skipping \"{}\"",
                directory.display(),
                system.name
            );
            print_warning(progress_bar, &reason);
            report.add(Status::Skipped, &system.name, reason);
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
            &mut report,
        )
        .await?;
        // The store its thin OREs share, whole, its parity repairing it
        let store = system_store(connection, &system).await?;
        if store.is_dir() && checked_stores.insert(store.clone()) {
            check_system_store(progress_bar, &store, &mut report).await;
        }
        print_separator(progress_bar);
    }
    Ok(report)
}

async fn check_system_store(progress_bar: &ProgressBar, store: &Path, report: &mut Report) {
    let path = store.display().to_string();
    let repair = !report.report_only;
    match check_store(progress_bar, store, repair).await {
        Ok(checked) if checked.lost_groups > 0 => {
            let games: Vec<String> = checked
                .lost_games
                .iter()
                .map(|game| game.display().to_string())
                .collect();
            let games = games.join(", ");
            let groups = checked.lost_groups;
            if repair {
                let reason =
                    format!("\"{path}\" has {groups} group(s) past repair, used by: {games}");
                print_error(progress_bar, &reason);
                report.add(Status::Error, path, reason);
            } else {
                let reason = format!("{groups} damaged group(s), used by: {games}");
                print_error(progress_bar, &format!("\"{path}\": {reason}"));
                report.add(Status::Failed, path, reason);
            }
        }
        // damage in the parity alone harms no game yet
        Ok(checked) if checked.damaged > checked.repaired => {
            let reason = format!("{} damaged block(s)", checked.damaged - checked.repaired);
            print_error(progress_bar, &format!("\"{path}\": {reason}"));
            report.add(Status::Failed, path, reason);
        }
        Ok(checked) if checked.repaired > 0 => {
            let reason = format!("{} damaged block(s) repaired", checked.repaired);
            report.add(Status::Repaired, path, reason);
        }
        Ok(_) => {}
        Err(error) => {
            let reason = format!("{error:#}");
            print_error(progress_bar, &reason);
            report.add(Status::Error, path, reason);
        }
    }
}

/// Whether every file of `system` is where its row says.
async fn has_all_romfiles(connection: &mut SqliteConnection, system: &System) -> bool {
    let mut directories = RomDirectories::default();
    for romfile in find_romfiles_by_system_id(connection, system.id).await {
        let path = directories
            .resolve(connection, romfile.system_id, &romfile.path)
            .await;
        if !path.is_file() {
            return false;
        }
    }
    true
}

async fn check_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    games: Vec<Game>,
    size: bool,
    report: &mut Report,
) -> Result<()> {
    let roms: Vec<Rom> = find_roms_with_romfile_by_game_ids(
        connection,
        &games.iter().map(|game| game.id).collect::<Vec<i64>>(),
    )
    .await
    .into_iter()
    // a MAME `<disk>` is not original, being a CHD, and is checked all the same
    .filter(|rom| rom.original || rom.disk)
    .collect();
    let payloads_failed =
        crate::alloy::check_payloads(connection, progress_bar, system, &roms).await?;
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

    let mut errors = 0;
    let mut moved = 0;
    let mut skipped = 0;
    // the games of the disks a CHD let go of, in whichever system lists them
    let mut unlinked_game_ids: Vec<i64> = vec![];
    let mut unlinked_rom_ids: Vec<i64> = vec![];

    for romfile in &romfiles {
        let romfile_path = romfile.as_common(connection).await?.path;
        let file_name = romfile_path.file_name().unwrap().to_string_lossy();
        // a NUS title's contents are named by their bare ID
        let romfile_extension = romfile_path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let romfile_roms = roms_by_romfile_id.remove(&romfile.id).unwrap();

        print_subheader(progress_bar, &format!("Processing \"{file_name}\""));

        let result = match open_error(&romfile_path) {
            Some(unverifiable) => Err(unverifiable),
            None if ARCHIVE_EXTENSIONS.contains(&romfile_extension) => Ok(check_archive(
                connection,
                progress_bar,
                system,
                &games_by_id,
                &header,
                romfile,
                romfile_roms,
            )
            .await
            .map(|()| Vec::new())),
            None if CHD_EXTENSION == romfile_extension => {
                check_chd(connection, progress_bar, &header, romfile, &romfile_roms).await
            }
            None => match check_file(
                connection,
                progress_bar,
                &header,
                romfile,
                romfile_extension,
                &romfile_roms,
            )
            .await
            {
                Ok(result) => Ok(result.map(|()| Vec::new())),
                Err(error) => {
                    skipped += 1;
                    let reason = format!("\"{file_name}\" could not be checked: {error:#}");
                    print_error(progress_bar, &reason);
                    report.add(Status::Error, &romfile.path, reason);
                    continue;
                }
            },
        };

        match result {
            Err(unverifiable) => {
                skipped += 1;
                let reason = unverifiable.warning(&file_name);
                print_warning(progress_bar, &reason);
                report.add(Status::Skipped, &romfile.path, reason);
            }
            Ok(Err(error)) => {
                errors += 1;
                let mut reason = format!("{error:#}");
                print_error(
                    progress_bar,
                    &format!("Integrity check failed for \"{file_name}\": {reason}"),
                );
                let mut status = Status::Failed;
                if !report.report_only {
                    match move_to_trash(connection, progress_bar, system, romfile).await {
                        Ok(game_ids) => {
                            unlinked_game_ids.extend(game_ids);
                            moved += 1;
                            status = Status::Moved;
                        }
                        Err(error) => {
                            let left = format!("could not be moved to Trash: {error:#}");
                            print_error(progress_bar, &format!("\"{file_name}\" {left}"));
                            reason = format!("{reason}, and \"{file_name}\" {left}");
                        }
                    }
                }
                report.add(status, &romfile.path, reason);
            }
            Ok(Ok(unlinked)) => {
                print_success(progress_bar, &format!("\"{file_name}\" OK"));
                report.passed += 1;
                let missing = if report.report_only {
                    "it would become missing"
                } else {
                    "which is now missing"
                };
                for rom in &unlinked {
                    print_warning(
                        progress_bar,
                        &format!("\"{file_name}\" does not hold \"{}\", {missing}", rom.name),
                    );
                    report.add(
                        Status::Unlinked,
                        &rom.name,
                        format!("\"{file_name}\" does not hold it"),
                    );
                }
                if report.report_only {
                    continue;
                }
                for rom in &unlinked {
                    unlinked_rom_ids.push(rom.id);
                    unlinked_game_ids.push(rom.game_id);
                }
                if size {
                    romfile
                        .as_common(connection)
                        .await?
                        .update(connection, progress_bar, romfile.id)
                        .await?;
                }
            }
        }
    }

    let checked = romfiles.len() - skipped;
    let passed = checked - errors;
    let mut note = String::new();
    if errors > moved {
        note.push_str(&format!(", {} failed and left in place", errors - moved));
    }
    if skipped > 0 {
        note.push_str(&format!(", {skipped} skipped"));
    }
    if errors > 0 {
        let moved = match moved {
            0 => String::new(),
            moved => format!(", {moved} moved to trash"),
        };
        print_warning(
            progress_bar,
            &format!("{passed}/{checked} files passed{moved}{note}"),
        );
    } else if skipped > 0 {
        print_warning(
            progress_bar,
            &format!("{checked} files passed integrity check{note}"),
        );
    } else {
        print_success(
            progress_bar,
            &format!("All {checked} files passed integrity check"),
        );
    }
    // a disk its CHD let go of is missing from its game, though no file failed
    if moved > 0 || !unlinked_game_ids.is_empty() {
        let mut transaction = begin_immediate_transaction(connection).await;
        // along with the completion: stopped before, the check finds them again
        for rom_id in unlinked_rom_ids {
            update_rom_romfile(&mut transaction, rom_id, None).await;
        }
        compute_system_completion(&mut transaction, progress_bar, system).await?;
        // in another system too, when its disk was linked to the CHD of this one's
        let mut other_system_ids: Vec<i64> =
            find_games_by_ids(&mut transaction, &unlinked_game_ids)
                .await
                .into_iter()
                .map(|game| game.system_id)
                .filter(|system_id| *system_id != system.id)
                .collect();
        other_system_ids.sort_unstable();
        other_system_ids.dedup();
        for system_id in other_system_ids {
            let other_system = find_system_by_id(&mut transaction, system_id).await;
            compute_system_completion(&mut transaction, progress_bar, &other_system).await?;
        }
        commit_transaction(transaction).await;
    }

    if payloads_failed > 0 {
        let reason = format!("{payloads_failed} alloy recipes failed their check");
        report.add(Status::Error, &system.name, reason);
    }
    Ok(())
}

/// Check a file that is neither an archive nor a CHD as its format has it.
///
/// The inner result is the check's: a file failing it goes to the trash. The
/// outer one is an error reaching the check at all, which says nothing about the
/// file and stops the command.
async fn check_file(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    romfile: &Romfile,
    extension: &str,
    roms: &[&Rom],
) -> Result<Result<()>> {
    let common = romfile.as_common(connection).await?;
    Ok(match extension {
        CIA_EXTENSION => {
            let cia_romfile = common.as_cia();
            cia_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        CSO_EXTENSION | ZSO_EXTENSION => {
            let xso_romfile = common.as_xso().await?;
            xso_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        NSZ_EXTENSION => {
            let nsz_romfile = common.as_nsz()?;
            nsz_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        // the container as it is, then each file against its SHA-256
        _ if extension.eq_ignore_ascii_case(NUP_EXTENSION) => {
            let nup_romfile = common.as_nup()?;
            nup_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        ORE_EXTENSION => {
            let ore_romfile = common.as_ore()?;
            ore_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        RVZ_EXTENSION => {
            let rvz_romfile = common.as_rvz()?;
            rvz_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        WUX_EXTENSION => {
            let wux_romfile = common.as_wux()?;
            wux_romfile
                .check(connection, progress_bar, header, roms)
                .await
        }
        // a lossless WUA rebuilds its disc; any other is checked as it is
        WUA_EXTENSION => match common.clone().as_wua() {
            Ok(wua_romfile) => {
                wua_romfile
                    .check(connection, progress_bar, header, roms)
                    .await
            }
            Err(_) => common.check(connection, progress_bar, header, roms).await,
        },
        // a card's image behind a PSV or VCI header; a BlackFin dump is
        // checked as it is
        PSV_EXTENSION | VCI_EXTENSION => match common.clone().as_psv() {
            Ok(psv_romfile) => {
                psv_romfile
                    .check(connection, progress_bar, header, roms)
                    .await
            }
            Err(_) => common.check(connection, progress_bar, header, roms).await,
        },
        _ => common.check(connection, progress_bar, header, roms).await,
    })
}

/// Why a file cannot be opened, if it cannot. Nothing read shows it to be
/// corrupt, so it is skipped. A directory, which only Unix opens, goes on to fail.
fn open_error(path: &Path) -> Option<Unverifiable> {
    if path.is_dir() {
        return None;
    }
    let error = std::fs::File::open(path).err()?;
    Some(match error.kind() {
        ErrorKind::NotFound => Unverifiable::Missing,
        _ => Unverifiable::Unreadable(error),
    })
}

/// Why a file is skipped, neither failed nor moved: nothing read shows it to be corrupt.
enum Unverifiable {
    /// Its file is not there: `purge-roms -m` forgets it
    Missing,
    /// Its file cannot be opened: a missing permission, a symlink loop
    Unreadable(std::io::Error),
    /// A delta whose parent's CHD is not in the collection
    ParentMissing,
    /// A delta whose parent's CHD is missing, cannot be read or failed its own check
    ParentUnverified,
}

impl Unverifiable {
    fn warning(&self, file_name: &str) -> String {
        match self {
            Self::Missing => format!("The file of \"{file_name}\" is missing, skipping it"),
            Self::Unreadable(error) => {
                format!("The file of \"{file_name}\" cannot be read ({error}), skipping it")
            }
            Self::ParentMissing => {
                format!("The parent CHD of \"{file_name}\" is not in the collection, skipping it")
            }
            Self::ParentUnverified => format!(
                "\"{file_name}\" cannot be verified as its parent CHD is missing, cannot be read or failed its check, skipping it"
            ),
        }
    }
}

/// Checks a CHD, a delta through its parent's, against the images and disks
/// linked to it. The outer error skips it, the inner one fails it; the disks
/// returned are those it does not hold, for the caller to unlink.
async fn check_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    romfile: &Romfile,
    roms: &[&Rom],
) -> Result<Result<Vec<Rom>>, Unverifiable> {
    let chd_romfile = match romfile_as_chd(connection, romfile).await {
        Ok(chd_romfile) => chd_romfile,
        Err(error) => {
            // a delta converted with CHD_PARENTS opens through the CHD it was
            // converted against: when it opens on its own, that CHD is what failed
            if romfile.parent_id.is_some()
                && let Ok(delta) = romfile.as_common(connection).await
                && delta.as_chd().await.is_ok()
            {
                return Err(Unverifiable::ParentUnverified);
            }
            return Ok(Err(error));
        }
    };
    let linked_roms = find_roms_by_romfile_id(connection, romfile.id).await;
    // a delta whose own header has the SHA-1 of none of its disks, as a DAT
    // update can leave it, is the wrong CHD whatever state its parent's is in,
    // unless an image is linked to it too, which only reading it can tell
    if linked_roms.iter().all(|rom| !rom.original)
        && chd_romfile.parent_sha1.is_some()
        && !linked_roms.iter().filter(|rom| rom.disk).any(|rom| {
            compare_hash_and_size(rom, &chd_romfile.chd_sha1, 0, &HashAlgorithm::Sha1).is_ok()
        })
    {
        return Ok(Err(anyhow!("Checksum mismatch")));
    }
    if chd_romfile.parent_sha1.is_some() && chd_romfile.parent_romfile.is_none() {
        return Err(Unverifiable::ParentMissing);
    }
    let result = check_chd_roms(
        connection,
        progress_bar,
        header,
        &chd_romfile,
        roms,
        &linked_roms,
    )
    .await;
    if result.is_err()
        && chd_romfile.parent_romfile.is_some()
        && !chd_parent_passes(connection, progress_bar, &chd_romfile).await
    {
        return Err(Unverifiable::ParentUnverified);
    }
    Ok(result)
}

/// Checks the images among `roms` by what the CHD extracts to and, when `roms`
/// has a disk, the disks linked to the CHD by its SHA-1. It fails when an image
/// does, or when it holds no ROM linked to it; the disks it does not hold are
/// returned.
async fn check_chd_roms(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    chd_romfile: &ChdRomfile,
    roms: &[&Rom],
    linked_roms: &[Rom],
) -> Result<Vec<Rom>> {
    // a disk is no image: a CD's tracks are matched with the images in order
    let images: Vec<&Rom> = roms.iter().copied().filter(|rom| rom.original).collect();
    if !images.is_empty() {
        chd_romfile
            .check(connection, progress_bar, header, &images)
            .await?;
    }
    if !roms.iter().any(|rom| rom.disk) {
        return Ok(Vec::new());
    }
    // the disk a CHD holds may be of a game left out of `roms`, by `-g` or as it
    // is incomplete: it is compared with every disk linked to it
    let disks: Vec<&Rom> = linked_roms.iter().filter(|rom| rom.disk).collect();
    let not_held = chd_romfile.check_disk(progress_bar, &disks).await?;
    if not_held.len() == disks.len()
        && images.is_empty()
        && !chd_holds_image(connection, progress_bar, chd_romfile, linked_roms).await
    {
        bail!("Checksum mismatch");
    }
    Ok(not_held.into_iter().cloned().collect())
}

/// Whether a CHD holds the images of a game linked to it, in whichever system.
/// It is extracted to tell, so this is asked once it holds none of its disks.
async fn chd_holds_image(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    chd_romfile: &ChdRomfile,
    linked_roms: &[Rom],
) -> bool {
    // a game at a time: a CD's tracks are matched with its ROMs in order, and
    // those of two games come mixed, by name
    let mut images_by_game_id: IndexMap<i64, Vec<&Rom>> = IndexMap::new();
    for rom in linked_roms.iter().filter(|rom| rom.original) {
        images_by_game_id.entry(rom.game_id).or_default().push(rom);
    }
    for (game_id, images) in images_by_game_id {
        let game = find_game_by_id(connection, game_id).await;
        let header = find_header_by_system_id(connection, game.system_id).await;
        if chd_romfile
            .check(connection, progress_bar, &header, &images)
            .await
            .is_ok()
        {
            return true;
        }
    }
    false
}

/// Whether a delta's parent CHD verifies and is the one the delta's header names.
async fn chd_parent_passes(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    chd_romfile: &ChdRomfile,
) -> bool {
    let Some(parent) = &chd_romfile.parent_romfile else {
        return true;
    };
    let parent_chd = match find_romfile_by_file(connection, parent.system_id, &parent.path).await {
        Ok(Some(parent_romfile)) => romfile_as_chd(connection, &parent_romfile).await,
        _ => parent.clone().as_chd().await,
    };
    match parent_chd {
        Ok(parent_chd) => parent_chd
            .verify(progress_bar)
            .await
            .is_ok_and(|chd_sha1| chd_romfile.parent_sha1.as_ref() == Some(&chd_sha1)),
        Err(_) => false,
    }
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
    if header.is_none() {
        return check_unheadered_archive(
            connection,
            progress_bar,
            system,
            games_by_id,
            romfile,
            roms,
        )
        .await;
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

async fn check_unheadered_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    games_by_id: &HashMap<i64, &Game>,
    romfile: &Romfile,
    roms: Vec<&Rom>,
) -> Result<()> {
    let common_romfile = romfile.as_common(connection).await?;
    let entries = parse_archive_entries(&common_romfile.path).await?;
    let mut seen_entry_names: HashSet<&str> = HashSet::with_capacity(entries.len());
    for (entry_path, _, _) in &entries {
        if !seen_entry_names.insert(entry_path.as_str()) {
            bail!(
                "Duplicate archive entry \"{}\" in \"{}\"",
                entry_path,
                common_romfile.path.display()
            );
        }
    }
    let need_crc = roms.iter().any(|rom| rom.crc.is_some());
    let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
    let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
    let mut hash_cache = ArchiveHashCache::new(need_crc, need_md5, need_sha1);
    let mut matched_entries: IndexMap<String, (u64, String, Vec<&Rom>)> = IndexMap::new();

    for rom in &roms {
        let game_name = games_by_id.get(&rom.game_id).map(|game| game.name.as_str());
        let (entry_name, size, crc) = resolve_rom_entry_cached(
            connection,
            progress_bar,
            &common_romfile.path,
            &entries,
            rom,
            game_name,
            Some(&mut hash_cache),
        )
        .await?;
        matched_entries
            .entry(entry_name)
            .or_insert_with(|| (size, crc, Vec::new()))
            .2
            .push(rom);
    }

    for (entry_name, (size, crc, entry_roms)) in &matched_entries {
        print_action(
            progress_bar,
            &format!("Checking \"{}\" ({})", common_romfile, entry_name),
        );
        let entry_need_crc = entry_roms.iter().any(|rom| rom.crc.is_some());
        let entry_need_md5 = entry_roms.iter().any(|rom| rom.md5.is_some());
        let entry_need_sha1 = entry_roms.iter().any(|rom| rom.sha1.is_some());
        let entry = (entry_name.clone(), *size, crc.clone());
        let hashes = hash_archive_entry(
            connection,
            progress_bar,
            &common_romfile.path,
            &entry,
            entry_need_crc,
            entry_need_md5,
            entry_need_sha1,
            Some(&mut hash_cache),
        )
        .await?;

        for rom in entry_roms {
            get_hash_algorithm(rom)?;
            if let Some(hash) = hashes.crc.as_deref()
                && rom.crc.is_some()
            {
                compare_hash_and_size(rom, hash, hashes.size, &HashAlgorithm::Crc)?;
            }
            if let Some(hash) = hashes.md5.as_deref()
                && rom.md5.is_some()
            {
                compare_hash_and_size(rom, hash, hashes.size, &HashAlgorithm::Md5)?;
            }
            if let Some(hash) = hashes.sha1.as_deref()
                && rom.sha1.is_some()
            {
                compare_hash_and_size(rom, hash, hashes.size, &HashAlgorithm::Sha1)?;
            }
        }
    }

    let unclaimed: Vec<&(String, u64, String)> = entries
        .iter()
        .filter(|(path, _, _)| !matched_entries.contains_key(path))
        .collect();
    if !unclaimed.is_empty() {
        let checked_ids: HashSet<i64> = roms.iter().map(|rom| rom.id).collect();
        let other_linked_roms: Vec<Rom> = find_roms_by_romfile_id(connection, romfile.id)
            .await
            .into_iter()
            .filter(|r| !checked_ids.contains(&r.id))
            .collect();
        for (entry_path, entry_size, entry_crc) in unclaimed {
            if !is_safe_relative_name(entry_path) {
                bail!(
                    "Unsafe archive entry path \"{}\" in \"{}\"",
                    entry_path,
                    common_romfile.path.display()
                );
            }
            let claimed_by_other_linked_rom = other_linked_roms.iter().any(|r| {
                entry_matches(entry_path, &r.name)
                    && r.size >= 0
                    && *entry_size == r.size as u64
                    && (r.crc.is_none() || crc_matches(r, entry_crc))
            });
            if !claimed_by_other_linked_rom {
                if system.arcade {
                    print_warning(
                        progress_bar,
                        &format!(
                            "Unregistered archive member \"{}\" in \"{}\"",
                            entry_path,
                            common_romfile.path.display()
                        ),
                    );
                } else if !find_roms_with_romfile_by_size_and_crc_and_system_id(
                    connection,
                    *entry_size as i64,
                    entry_crc,
                    system.id,
                )
                .await
                .iter()
                .any(|rom| !checked_ids.contains(&rom.id) && entry_matches(entry_path, &rom.name))
                {
                    // the ROM of another game that has its own file elsewhere is spared:
                    // `convert-roms` leaves those it extracted in an archive that games share
                    bail!("file not found in DB {}", entry_path);
                }
            }
        }
    }

    Ok(())
}

/// Moves a file that failed its check to Trash. Its ROMs let go of it: they are
/// missing, so that a good copy can be imported, and a sort leaves this one
/// there. Returns their games. Commits: what fails or stops the check later leaves
/// no moved file under its old path in the database, nor its game complete.
async fn move_to_trash(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    romfile: &Romfile,
) -> Result<HashSet<i64>> {
    let mut transaction = begin_immediate_transaction(connection).await;
    let common_romfile = romfile.as_common(&mut transaction).await?;
    let new_path = get_trash_path(&mut transaction, Some(system), &common_romfile.path).await?;
    common_romfile
        .rename(progress_bar, &new_path, false)
        .await?
        .update(&mut transaction, progress_bar, romfile.id)
        .await?;
    let mut game_ids = HashSet::new();
    for rom in find_roms_by_romfile_id(&mut transaction, romfile.id).await {
        update_rom_romfile(&mut transaction, rom.id, None).await;
        game_ids.insert(rom.game_id);
    }
    update_games_completion_by_system_id(&mut transaction, system.id).await;
    update_system_completion(&mut transaction, system.id).await;
    commit_transaction(transaction).await;
    Ok(game_ids)
}

#[cfg(test)]
mod tests;
