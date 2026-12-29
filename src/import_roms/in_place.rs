use super::outcome::{
    note_failure, note_member, note_member_rom, note_needs_choice, note_present, note_stored,
};
use crate::archive::{
    ZipEntryHash, entry_matches, hash_zip_entries, parse_archive_entries, rom_matches_hashes,
};
use crate::common::*;
use crate::database::*;
use crate::model::*;
use crate::progress::*;
use crate::util::is_safe_relative_name;
use anyhow::Result;
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};

/// Precomputed per-system game index and live merging state for `--in-place`
/// runs, avoiding a full `games` table scan on every archive and keeping the
/// in-memory merging strategy synchronized if an archive promotes `Split` to
/// `Merged`.
pub(super) struct InPlaceIndex {
    all_games: Vec<Game>,
    by_name: HashMap<String, usize>,
    clones_by_parent: HashMap<i64, Vec<usize>>,
    merging: i64,
}

impl InPlaceIndex {
    pub(super) async fn load(connection: &mut SqliteConnection, system: &System) -> Self {
        let all_games = find_games_by_system_id(connection, system.id).await;
        let mut by_name = HashMap::with_capacity(all_games.len());
        let mut clones_by_parent: HashMap<i64, Vec<usize>> = HashMap::new();
        for (idx, game) in all_games.iter().enumerate() {
            by_name.entry(game.name.clone()).or_insert(idx);
            if let Some(parent_id) = game.parent_id {
                clones_by_parent.entry(parent_id).or_default().push(idx);
            }
        }
        Self {
            all_games,
            by_name,
            clones_by_parent,
            merging: system.merging,
        }
    }

    /// The game at `target_idx`, then, for a parent, all its descendant clones.
    /// BIOS games use bios_id (not parent_id) so they stay scoped to
    /// themselves, and standalone split clone ZIPs stay scoped to that clone.
    fn family(&self, target_idx: usize) -> Vec<&Game> {
        let target_game = &self.all_games[target_idx];
        let mut family = vec![target_game];
        if target_game.parent_id.is_some() {
            return family;
        }
        let mut seen = HashSet::from([target_game.id]);
        let mut cursor = 0;
        while cursor < family.len() {
            let clones = self.clones_by_parent.get(&family[cursor].id);
            cursor += 1;
            for &idx in clones.into_iter().flatten() {
                let clone = &self.all_games[idx];
                if seen.insert(clone.id) {
                    family.push(clone);
                }
            }
        }
        family
    }

    #[cfg(test)]
    pub(super) fn merging(&self) -> i64 {
        self.merging
    }
}

/// Whether an archive already in the database as `existing` may be adopted,
/// saying why when it may not.
fn can_adopt_again(
    progress_bar: &ProgressBar,
    system: &System,
    romfile: &CommonRomfile,
    existing: &Romfile,
    force: bool,
) -> bool {
    let reason = if existing.system_id.is_some() && existing.system_id != Some(system.id) {
        "already owned by another system"
    } else if existing.romfile_type == RomfileType::Stub as i64 {
        "path is tracked as a clone stub"
    } else {
        if !force {
            print_skip(progress_bar, "Already in database");
            note_present();
        }
        return force;
    };
    print_warning(
        progress_bar,
        &format!("Skipping \"{}\": {reason}", romfile.path.display()),
    );
    note_failure(reason);
    false
}

/// The ROMs a family's archive may hold, disks aside.
struct FamilyRoms {
    own: Vec<Rom>,
    /// Loaded only to classify bundled copies as informational rather than
    /// unmatched, the BIOS ones included.
    inherited: Vec<Rom>,
}

async fn load_family_roms(connection: &mut SqliteConnection, family: &[&Game]) -> FamilyRoms {
    let mut own = Vec::new();
    let mut inherited = Vec::new();
    // a BIOS in the family has its ROMs loaded as its own
    let mut seen_ids: HashSet<i64> = family.iter().map(|game| game.id).collect();
    for game in family {
        own.extend(find_roms_by_game_id_no_parents(connection, game.id).await);
        inherited.extend(find_roms_by_game_id_parents_only(connection, game.id).await);
        if let Some(bios_id) = game.bios_id
            && seen_ids.insert(bios_id)
        {
            inherited.extend(find_roms_by_game_id_no_parents(connection, bios_id).await);
        }
    }
    own.retain(|rom| !rom.disk);
    inherited.retain(|rom| !rom.disk);
    FamilyRoms { own, inherited }
}

/// The archive members matching a ROM, as indices of its entries.
#[derive(Clone, Default)]
struct RomMembers {
    direct: Vec<usize>,
    /// Those under the subfolder of another game of the family.
    fallback: Vec<usize>,
}

fn is_rom(entry: &ZipEntryHash, rom: &Rom) -> bool {
    rom_matches_hashes(
        rom,
        entry.size,
        &entry.crc,
        Some(&entry.md5),
        Some(&entry.sha1),
    )
}

/// The members matching each of `own_roms`, in their order. A member matching
/// none is reported.
fn match_members(
    progress_bar: &ProgressBar,
    entries: &[ZipEntryHash],
    family: &[&Game],
    own_roms: &[Rom],
    inherited_roms: &[Rom],
) -> Vec<RomMembers> {
    let ids_by_name: HashMap<&str, i64> = family
        .iter()
        .map(|game| (game.name.as_str(), game.id))
        .collect();
    let mut members = vec![RomMembers::default(); own_roms.len()];
    for (entry_idx, entry) in entries.iter().enumerate() {
        let name = entry.path.as_str();
        // a member in a game's subfolder
        let scoped = name
            .split_once('/')
            .and_then(|(dir, rest)| Some((*ids_by_name.get(dir)?, rest)));
        let mut matched_any = false;
        for (rom, members) in own_roms.iter().zip(&mut members) {
            let is_direct = rom.name == name || scoped == Some((rom.game_id, rom.name.as_str()));
            // a ROM shared by sibling clones whose name collides with the
            // parent's may be stored once under one clone's subfolder
            let is_fallback = scoped.is_some_and(|(_, rest)| rom.name == rest);
            if (is_direct || is_fallback) && is_rom(entry, rom) {
                matched_any = true;
                match is_direct {
                    true => members.direct.push(entry_idx),
                    false => members.fallback.push(entry_idx),
                }
            }
        }
        if matched_any {
            continue;
        }
        if inherited_roms
            .iter()
            .any(|rom| entry_matches(name, &rom.name) && is_rom(entry, rom))
        {
            print_skip(
                progress_bar,
                &format!("Skipping inherited/BIOS member \"{name}\""),
            );
        } else {
            print_warning(
                progress_bar,
                &format!("Unmatched archive member \"{name}\""),
            );
        }
    }
    members
}

/// The ROMs to link to the archive: those with a member, unless their members
/// differ or, without `force`, another archive has them already.
fn choose_roms<'a>(
    progress_bar: &ProgressBar,
    entries: &[ZipEntryHash],
    family: &[&Game],
    own_roms: &'a [Rom],
    members: &[RomMembers],
    existing_romfile_id: Option<i64>,
    force: bool,
) -> Vec<&'a Rom> {
    let names_by_id: HashMap<i64, &str> = family
        .iter()
        .map(|game| (game.id, game.name.as_str()))
        .collect();
    let mut chosen = Vec::new();
    for (rom, RomMembers { direct, fallback }) in own_roms.iter().zip(members) {
        let entry_indices = if direct.is_empty() { fallback } else { direct };
        let Some((&first, others)) = entry_indices.split_first() else {
            continue;
        };
        let game_name = names_by_id[&rom.game_id];

        let first = &entries[first];
        let all_identical = others.iter().all(|&idx| {
            let other = &entries[idx];
            other.size == first.size
                && other.crc == first.crc
                && other.md5 == first.md5
                && other.sha1 == first.sha1
        });
        if !all_identical {
            print_warning(
                progress_bar,
                &format!(
                    "Ambiguous archive members for \"{}\" in \"{game_name}\", skipping ROM",
                    rom.name
                ),
            );
            continue;
        }
        if direct.len() > 1 {
            print_warning(
                progress_bar,
                &format!(
                    "Duplicate archive members for \"{}\" in \"{game_name}\"",
                    rom.name
                ),
            );
        }

        if rom.romfile_id.is_some() && rom.romfile_id != existing_romfile_id && !force {
            print_warning(
                progress_bar,
                &format!(
                    "ROM \"{}\" in \"{game_name}\" is already linked to another archive, skipping (use --force to override)",
                    rom.name
                ),
            );
            continue;
        }
        chosen.push(rom);
    }
    chosen
}

/// Whether `rom` already has the file `romfile_id`.
fn is_linked(rom: &Rom, romfile_id: Option<i64>) -> bool {
    rom.romfile_id.is_some() && rom.romfile_id == romfile_id
}

/// Tells of each member what its ROM's being `chosen`, or not, made of it. A
/// ROM not chosen loses its link to the archive's `existing_romfile_id`.
fn note_members(
    entries: &[ZipEntryHash],
    own_roms: &[Rom],
    inherited_roms: &[Rom],
    members: &[RomMembers],
    chosen: &[&Rom],
    existing_romfile_id: Option<i64>,
) {
    let is_elsewhere =
        |rom: &Rom| rom.romfile_id.is_some() && rom.romfile_id != existing_romfile_id;
    let chosen: HashSet<i64> = chosen.iter().map(|rom| rom.id).collect();
    let mut roms_by_entry: Vec<Vec<&Rom>> = vec![vec![]; entries.len()];
    for (rom, RomMembers { direct, fallback }) in own_roms.iter().zip(members) {
        for index in direct.iter().chain(fallback) {
            roms_by_entry[*index].push(rom);
        }
    }
    for (entry, roms) in entries.iter().zip(roms_by_entry) {
        note_member(&entry.path);
        let is_new = |rom: &Rom| chosen.contains(&rom.id) && !is_linked(rom, existing_romfile_id);
        if let Some(rom) = roms.iter().find(|rom| is_new(rom)) {
            note_member_rom(rom);
        } else if roms
            .iter()
            .any(|rom| chosen.contains(&rom.id) || is_elsewhere(rom))
            || (roms.is_empty()
                && inherited_roms.iter().any(|rom| {
                    (!chosen.is_empty() || is_elsewhere(rom))
                        && entry_matches(&entry.path, &rom.name)
                        && is_rom(entry, rom)
                }))
        {
            // a copy of a ROM of the parent or BIOS is in the library with its set
            note_present();
        } else if !roms.is_empty() {
            // its members of that name differ
            note_needs_choice();
        }
    }
}

/// Adopt an existing arcade ZIP archive where it sits inside `ROM_DIRECTORY`
/// without extracting it. Once registered, it is an ordinary managed romfile
/// that `sort-roms` or `rebuild-roms` can move, rename, or rebuild.
pub(super) async fn import_archive_in_place(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    index: &mut InPlaceIndex,
    romfile: CommonRomfile,
    force: bool,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let mut system_ids = HashSet::new();
    let mut game_ids = HashSet::new();

    let scoped = romfile.clone().with_system(Some(system.id));
    let Ok(relative_path) = scoped.get_relative_path(connection).await else {
        print_warning(
            progress_bar,
            &format!(
                "Skipping \"{}\": path is outside ROM_DIRECTORY",
                romfile.path.display()
            ),
        );
        note_failure("it is outside ROM_DIRECTORY");
        return Ok((system_ids, game_ids));
    };
    if relative_path
        .components()
        .any(|component| component.as_os_str() == "Trash")
    {
        print_warning(
            progress_bar,
            &format!(
                "Skipping \"{}\": path is inside a Trash directory",
                romfile.path.display()
            ),
        );
        note_failure("it is inside a Trash directory");
        return Ok((system_ids, game_ids));
    }

    let existing = find_romfile_by_file(connection, Some(system.id), &romfile.path).await?;
    if let Some(existing_row) = &existing
        && !can_adopt_again(progress_bar, system, &romfile, existing_row, force)
    {
        return Ok((system_ids, game_ids));
    }

    let Some(stem) = romfile.path.file_stem().and_then(|s| s.to_str()) else {
        print_warning(
            progress_bar,
            &format!(
                "Skipping \"{}\": invalid archive filename",
                romfile.path.display()
            ),
        );
        note_failure("its name is not valid text");
        return Ok((system_ids, game_ids));
    };

    let Some(&target_idx) = index.by_name.get(stem) else {
        print_warning(
            progress_bar,
            &format!("No matching game \"{}\" in \"{}\"", stem, system.name),
        );
        return Ok((system_ids, game_ids));
    };

    let target_game = &index.all_games[target_idx];
    let family: Vec<&Game> = index.family(target_idx);
    let FamilyRoms {
        own: own_roms,
        inherited: inherited_roms,
    } = load_family_roms(connection, &family).await;

    // check-roms would move the whole ZIP to the trash
    if let Some((name, _, _)) = parse_archive_entries(&romfile.path)
        .await?
        .into_iter()
        .find(|(name, _, _)| !is_safe_relative_name(name))
    {
        print_warning(
            progress_bar,
            &format!(
                "Skipping \"{}\": unsafe archive member \"{}\"",
                romfile.path.display(),
                name
            ),
        );
        note_failure(format!("unsafe archive member \"{name}\""));
        return Ok((system_ids, game_ids));
    }
    let entries = hash_zip_entries(
        progress_bar,
        Some(&format!("Hashing \"{}\"", romfile.path.display())),
        &romfile.path,
        None,
    )
    .await?;

    let members = match_members(progress_bar, &entries, &family, &own_roms, &inherited_roms);
    let matched_roms = choose_roms(
        progress_bar,
        &entries,
        &family,
        &own_roms,
        &members,
        existing.as_ref().map(|row| row.id),
        force,
    );
    note_members(
        &entries,
        &own_roms,
        &inherited_roms,
        &members,
        &matched_roms,
        existing.as_ref().map(|row| row.id),
    );

    if matched_roms.is_empty() {
        if force && let Some(existing_row) = existing {
            let previously_linked = find_roms_by_romfile_id(connection, existing_row.id).await;
            if !previously_linked.is_empty() {
                for old_rom in previously_linked {
                    update_rom_romfile(connection, old_rom.id, None).await;
                    game_ids.insert(old_rom.game_id);
                }
                system_ids.insert(system.id);
            }
            delete_romfile_by_id(connection, existing_row.id).await;
        }
        print_warning(
            progress_bar,
            &format!("No matching ROMs found in \"{}\"", romfile.path.display()),
        );
        return Ok((system_ids, game_ids));
    }

    let romfile_id = match existing {
        Some(existing_row) => {
            scoped
                .update(connection, progress_bar, existing_row.id)
                .await?;
            existing_row.id
        }
        None => {
            scoped
                .create(
                    connection,
                    progress_bar,
                    RomfileType::Romfile,
                    Some(system.id),
                )
                .await?
        }
    };

    let mut matched_rom_ids: HashSet<i64> = HashSet::with_capacity(matched_roms.len());
    let mut linked_clone_rom = false;
    // one adopted again without a change adds nothing
    let new_roms = matched_roms.iter().copied();
    note_stored(new_roms.filter(|rom| !is_linked(rom, Some(romfile_id))));
    for rom in matched_roms {
        update_rom_romfile(connection, rom.id, Some(romfile_id)).await;
        matched_rom_ids.insert(rom.id);
        game_ids.insert(rom.game_id);
        if rom.game_id != target_game.id {
            linked_clone_rom = true;
        }
    }

    // clear links previously pointing at this romfile that are no longer valid
    let mut cleared_rom_ids: HashSet<i64> = HashSet::new();
    if force {
        for previously_linked in find_roms_by_romfile_id(connection, romfile_id).await {
            if !matched_rom_ids.contains(&previously_linked.id) {
                update_rom_romfile(connection, previously_linked.id, None).await;
                cleared_rom_ids.insert(previously_linked.id);
                game_ids.insert(previously_linked.game_id);
            }
        }
    }

    let check_clones_completion = linked_clone_rom || index.merging == Merging::Merged as i64;
    for game in family {
        if game.id != target_game.id && !check_clones_completion && !game_ids.contains(&game.id) {
            continue;
        }
        let missing = own_roms
            .iter()
            .filter(|rom| rom.game_id == game.id && !matched_rom_ids.contains(&rom.id))
            .filter(|rom| rom.romfile_id.is_none() || cleared_rom_ids.contains(&rom.id))
            .count();
        if missing > 0 {
            print_warning(
                progress_bar,
                &format!(
                    "Game \"{}\" is incomplete ({} ROM(s) missing)",
                    game.name, missing
                ),
            );
        }
    }

    if target_game.parent_id.is_none() && linked_clone_rom && index.merging == Merging::Split as i64
    {
        update_system_merging(connection, system.id, Merging::Merged).await;
        index.merging = Merging::Merged as i64;
    }

    system_ids.insert(system.id);
    let display_name = romfile
        .path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    print_success(
        progress_bar,
        &format!(
            "Adopted \"{}\" ({} ROM(s) linked)",
            display_name,
            matched_rom_ids.len()
        ),
    );

    Ok((system_ids, game_ids))
}
