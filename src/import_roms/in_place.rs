use crate::archive::{entry_matches, hash_zip_entries, rom_matches_hashes};
use crate::common::*;
use crate::database::*;
use crate::model::*;
use crate::progress::*;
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

    #[cfg(test)]
    pub(super) fn merging(&self) -> i64 {
        self.merging
    }
}

fn normalize_member_path(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return None;
    }
    if normalized
        .split('/')
        .any(|component| component.is_empty() || component == "." || component == "..")
    {
        return None;
    }
    Some(normalized)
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
        return Ok((system_ids, game_ids));
    }

    let existing = find_romfile_by_file(connection, Some(system.id), &romfile.path).await?;
    if let Some(ref existing_row) = existing {
        if existing_row.system_id.is_some() && existing_row.system_id != Some(system.id) {
            print_warning(
                progress_bar,
                &format!(
                    "Skipping \"{}\": already owned by another system",
                    romfile.path.display()
                ),
            );
            return Ok((system_ids, game_ids));
        }
        if existing_row.romfile_type == RomfileType::Stub as i64 {
            print_warning(
                progress_bar,
                &format!(
                    "Skipping \"{}\": path is tracked as a clone stub",
                    romfile.path.display()
                ),
            );
            return Ok((system_ids, game_ids));
        }
        if !force {
            print_skip(progress_bar, "Already in database");
            return Ok((system_ids, game_ids));
        }
    }

    let Some(stem) = romfile.path.file_stem().and_then(|s| s.to_str()) else {
        print_warning(
            progress_bar,
            &format!(
                "Skipping \"{}\": invalid archive filename",
                romfile.path.display()
            ),
        );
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
    let mut family_indices: Vec<usize> = vec![target_idx];
    let mut family_game_ids: HashSet<i64> = HashSet::from([target_game.id]);

    // a parent pulls in all descendant clones; BIOS games use bios_id (not
    // parent_id) so they stay scoped to themselves, and standalone split clone
    // ZIPs stay scoped to that clone
    if target_game.parent_id.is_none() {
        let mut cursor = 0;
        while cursor < family_indices.len() {
            let parent_id = index.all_games[family_indices[cursor]].id;
            cursor += 1;
            if let Some(children) = index.clones_by_parent.get(&parent_id) {
                for &child_idx in children {
                    let child_id = index.all_games[child_idx].id;
                    if family_game_ids.insert(child_id) {
                        family_indices.push(child_idx);
                    }
                }
            }
        }
    }

    let family_games_by_name: HashMap<&str, i64> = family_indices
        .iter()
        .map(|&idx| (index.all_games[idx].name.as_str(), index.all_games[idx].id))
        .collect();
    let family_games_by_id: HashMap<i64, &Game> = family_indices
        .iter()
        .map(|&idx| (index.all_games[idx].id, &index.all_games[idx]))
        .collect();

    // inherited and BIOS ROMs are loaded only to classify bundled copies as
    // informational rather than unmatched
    let mut own_roms: Vec<Rom> = Vec::new();
    let mut own_roms_by_game: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut inherited_or_bios_roms: Vec<Rom> = Vec::new();
    let mut seen_bios_ids: HashSet<i64> = HashSet::new();

    for &idx in &family_indices {
        let game = &index.all_games[idx];
        let roms = find_roms_by_game_id_no_parents(connection, game.id).await;
        for rom in roms {
            if !rom.disk {
                let rom_idx = own_roms.len();
                own_roms.push(rom);
                own_roms_by_game.entry(game.id).or_default().push(rom_idx);
            }
        }
        let inherited = find_roms_by_game_id_parents_only(connection, game.id).await;
        inherited_or_bios_roms.extend(inherited.into_iter().filter(|rom| !rom.disk));

        if let Some(bios_id) = game.bios_id
            && !family_game_ids.contains(&bios_id)
            && seen_bios_ids.insert(bios_id)
        {
            let bios_roms = find_roms_by_game_id_no_parents(connection, bios_id).await;
            inherited_or_bios_roms.extend(bios_roms.into_iter().filter(|rom| !rom.disk));
        }
    }

    let entries = match hash_zip_entries(&romfile.path, None).await {
        Ok(entries) => entries,
        Err(err) => {
            print_error(progress_bar, &format!("{err:#}"));
            return Ok((system_ids, game_ids));
        }
    };

    let mut matches_by_rom: HashMap<usize, Vec<usize>> = HashMap::new();
    for (entry_idx, entry) in entries.iter().enumerate() {
        let Some(normalized) = normalize_member_path(&entry.path) else {
            print_warning(
                progress_bar,
                &format!("Skipping unsafe archive member \"{}\"", entry.path),
            );
            continue;
        };

        let mut scoped_candidates: Vec<usize> = if let Some((dir, rest)) =
            normalized.split_once('/')
            && let Some(&scoped_game_id) = family_games_by_name.get(dir)
        {
            let mut candidates: Vec<usize> = own_roms_by_game
                .get(&scoped_game_id)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&rom_idx| {
                    let rom = &own_roms[rom_idx];
                    rom.name == rest || rom.name == normalized
                })
                .collect();
            for (rom_idx, rom) in own_roms.iter().enumerate() {
                if rom.game_id != scoped_game_id && rom.name == normalized {
                    candidates.push(rom_idx);
                }
            }
            candidates
        } else {
            own_roms
                .iter()
                .enumerate()
                .filter(|(_, rom)| rom.name == normalized)
                .map(|(rom_idx, _)| rom_idx)
                .collect()
        };
        scoped_candidates.sort_unstable();
        scoped_candidates.dedup();

        let exact_matches: Vec<usize> = scoped_candidates
            .into_iter()
            .filter(|&rom_idx| {
                rom_matches_hashes(
                    &own_roms[rom_idx],
                    entry.size,
                    &entry.crc,
                    Some(&entry.md5),
                    Some(&entry.sha1),
                )
            })
            .collect();

        if exact_matches.is_empty() {
            let is_inherited_or_bios = inherited_or_bios_roms.iter().any(|rom| {
                entry_matches(&normalized, &rom.name)
                    && rom_matches_hashes(
                        rom,
                        entry.size,
                        &entry.crc,
                        Some(&entry.md5),
                        Some(&entry.sha1),
                    )
            });
            if is_inherited_or_bios {
                print_info(
                    progress_bar,
                    &format!("Skipping inherited/BIOS member \"{}\"", entry.path),
                );
            } else {
                print_warning(
                    progress_bar,
                    &format!("Unmatched archive member \"{}\"", entry.path),
                );
            }
        } else {
            for rom_idx in exact_matches {
                matches_by_rom.entry(rom_idx).or_default().push(entry_idx);
            }
        }
    }

    let existing_romfile_id = existing.as_ref().map(|row| row.id);
    let mut matched_rom_indices: Vec<usize> = Vec::new();
    for (rom_idx, rom) in own_roms.iter().enumerate() {
        let Some(entry_indices) = matches_by_rom.get(&rom_idx) else {
            continue;
        };
        let game = family_games_by_id[&rom.game_id];

        if entry_indices.len() > 1 {
            let first = &entries[entry_indices[0]];
            let all_identical = entry_indices[1..].iter().all(|&idx| {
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
                        "Ambiguous archive members for \"{}\" in \"{}\", skipping ROM",
                        rom.name, game.name
                    ),
                );
                continue;
            }
            print_warning(
                progress_bar,
                &format!(
                    "Duplicate archive members for \"{}\" in \"{}\"",
                    rom.name, game.name
                ),
            );
        }

        if let Some(other_rf_id) = rom.romfile_id
            && Some(other_rf_id) != existing_romfile_id
            && !force
        {
            print_warning(
                progress_bar,
                &format!(
                    "ROM \"{}\" in \"{}\" is already linked to another archive, skipping (use --force to override)",
                    rom.name, game.name
                ),
            );
            continue;
        }

        matched_rom_indices.push(rom_idx);
    }

    if matched_rom_indices.is_empty() {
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

    let mut matched_rom_ids: HashSet<i64> = HashSet::with_capacity(matched_rom_indices.len());
    let mut linked_clone_rom = false;
    for &rom_idx in &matched_rom_indices {
        let rom = &own_roms[rom_idx];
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
    for &idx in &family_indices {
        let game = &index.all_games[idx];
        if game.id != target_game.id && !check_clones_completion && !game_ids.contains(&game.id) {
            continue;
        }
        let missing = own_roms_by_game
            .get(&game.id)
            .into_iter()
            .flatten()
            .filter(|&&rom_idx| {
                let rom = &own_roms[rom_idx];
                if matched_rom_ids.contains(&rom.id) {
                    false
                } else if cleared_rom_ids.contains(&rom.id) {
                    true
                } else {
                    rom.romfile_id.is_none()
                }
            })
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
