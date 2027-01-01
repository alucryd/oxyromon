use super::{
    Leftovers, check_and_persist, completes_another_game, find_archived_roms, finish_conversion,
    first_outside_trash, is_taken, output_for, passes_check, place_output, print_diff,
    release_romfiles, skip_gdi_game, skip_unnamed_bin,
};
use crate::archive;
use crate::archive::AsArchive;
use crate::chd::ChdType;
use crate::common::*;
use crate::database::*;
use crate::generate_playlists::DISC_REGEX;
use crate::mimetype::*;
use crate::model::*;
use crate::ore::{
    AsOre, OreCompressionAlgorithm, OreProfile, OreRomfile, StoreSink, ToOre, by_ore, psn_to_ore,
    rom_set_to_ore, wiiu_to_ore,
};
use crate::progress::*;
use crate::ps3;
use crate::transcode::*;
use crate::util::*;
use crate::wux::{AsWua, ToWux, is_tmd_name, stored_ticket};
use anyhow::{Context, Result, bail};
use indexmap::map::IndexMap;
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::collections::HashMap;
use std::mem::drop;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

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
pub(super) async fn to_ore(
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

    let (archives, others) = partition_games_by_extensions(
        roms_by_game_id,
        &romfiles_by_id,
        &[ZIP_EXTENSION, SEVENZIP_EXTENSION],
    );

    let (cue_bins, others) =
        partition_games_by_all_extensions(others, &romfiles_by_id, &[CUE_EXTENSION, BIN_EXTENSION]);

    let (isos, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ISO_EXTENSION]);

    let (rvzs, others) = partition_games_by_extensions(others, &romfiles_by_id, &[RVZ_EXTENSION]);

    let (mut chds, others) =
        partition_games_by_extensions(others, &romfiles_by_id, &[CHD_EXTENSION]);
    // make sure children are converted before parents
    let lineage = ChdLineage::load(connection, &chds, &romfiles_by_id).await?;
    lineage.sort(&mut chds);

    let (ores, others) = partition_games_by_extensions(others, &romfiles_by_id, &[ORE_EXTENSION]);
    let ores = by_ore(ores, &romfiles_by_id);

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
            let Some(output) = output_for(progress_bar, &archive, ORE_EXTENSION).await? else {
                continue;
            };
            // Every file, its ticket too, which no DAT lists, in a folder
            // named after the archive
            let folder = tmp_directory.path().join(archive.path.file_stem().unwrap());
            create_directory(progress_bar, &folder, true).await?;
            for file in &files {
                file.to_common(progress_bar, &folder).await?;
            }
            let mut ore_romfile = title_to_ore(
                connection,
                progress_bar,
                &folder,
                None,
                output.path(),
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
            let outputs = [&mut ore_romfile.romfile];
            let Some(placed) =
                place_output(&mut transaction, progress_bar, output.path(), outputs).await?
            else {
                continue;
            };
            let (_, mut leftovers) = persist_title(
                &mut transaction,
                progress_bar,
                &roms,
                &[(romfile.id, archive.clone())],
                &ore_romfile,
                None,
                diff,
            )
            .await?;
            leftovers.placed_files = placed.placed_files;
            if !leftovers.files.is_empty()
                && completes_another_game(&mut transaction, progress_bar, &archive, &files, &roms)
                    .await
            {
                leftovers.files.clear();
            }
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
            let destination =
                create_tmp_directory_in(decoded.source.path.parent().unwrap()).await?;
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
                    _output: destination,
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
        let output = create_tmp_directory_in(decoded.source.path.parent().unwrap()).await?;
        let ore_romfile = decoded
            .inner
            .to_ore(progress_bar, &output.path(), compression_algorithm, profile)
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
        let cue_romfile = &cue_bin_romfile.cue_romfile;
        let Some(output) = output_for(progress_bar, cue_romfile, ORE_EXTENSION).await? else {
            continue;
        };
        let mut ore_romfile = cue_bin_romfile
            .to_ore(progress_bar, &output.path(), compression_algorithm, profile)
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

        let files = [&mut ore_romfile.romfile];
        let Some(mut leftovers) =
            place_output(&mut transaction, progress_bar, output.path(), files).await?
        else {
            continue;
        };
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
        let mut romfiles = vec![];
        for rom in roms {
            update_rom_romfile(&mut transaction, rom.id, Some(ore_romfile_id)).await;
            romfiles.push(&romfiles_by_id[&rom.romfile_id.unwrap()]);
        }

        leftovers.files = release_romfiles(&mut transaction, progress_bar, romfiles)
            .await?
            .files;
        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

    for roms in isos.values() {
        if skip_gdi_game(connection, progress_bar, roms, "ORE").await {
            continue;
        }
        let mut transaction = begin_transaction(connection).await;
        let rom = roms.first().unwrap();
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        let decoded = common_as_source(&mut transaction, romfile).await?;
        let Some(output) = output_for(progress_bar, &decoded.source, ORE_EXTENSION).await? else {
            continue;
        };
        let Some(ore_romfile) = skip_unsupported(
            progress_bar,
            decoded
                .inner
                .as_iso()?
                .to_ore_into(
                    progress_bar,
                    &output.path(),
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
                _output: output,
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
        let source = romfile.as_common(&mut transaction).await?;
        let Some(output) = output_for(progress_bar, &source, ORE_EXTENSION).await? else {
            continue;
        };
        let decoded = rvz_to_iso(&mut transaction, progress_bar, romfile, &tmp_directory).await?;
        let Some(ore_romfile) = skip_unsupported(
            progress_bar,
            decoded
                .inner
                .to_ore_into(
                    progress_bar,
                    &output.path(),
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
                _output: output,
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
        let Some(output) = output_for(progress_bar, &decoded.source, ORE_EXTENSION).await? else {
            continue;
        };
        let Some(ore_romfile) = skip_unsupported(
            progress_bar,
            decoded
                .inner
                .to_ore_rom(
                    progress_bar,
                    &output.path(),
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
                _output: output,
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
        let Some(output) = output_for(progress_bar, &source, ORE_EXTENSION).await? else {
            continue;
        };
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
            output.path(),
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
                _output: output,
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
                if is_taken(progress_bar, &path.with_extension(ORE_EXTENSION)) {
                    continue;
                }
                let tmp_directory = create_tmp_directory(connection).await?;
                let folder = tmp_directory.path().join(path.file_stem().unwrap());
                tokio::fs::create_dir(&folder).await?;
                let files = crate::cia::extract_title(progress_bar, path, &folder, true).await?;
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
                let name = folder.file_name().unwrap().to_string_lossy();
                let place = destination.join(format!("{name}.{ORE_EXTENSION}"));
                if is_taken(progress_bar, &place) {
                    continue;
                }
                (folder, destination)
            }
        };
        let output = create_tmp_directory_in(&destination).await?;
        let mut ore_romfile = title_to_ore(
            connection,
            progress_bar,
            &folder,
            cia.is_some().then_some(ctr_names),
            output.path(),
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
        let files = [&mut ore_romfile.romfile];
        let Some(placed) =
            place_output(&mut transaction, progress_bar, output.path(), files).await?
        else {
            continue;
        };
        let (_, mut leftovers) = persist_title(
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
        leftovers.placed_files = placed.placed_files;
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
        // a CD's is named after its cue sheet
        let mut source = chd_romfile.romfile.clone();
        if let Some(cue_rom) = cue_rom {
            source.path.set_file_name(&cue_rom.name);
        }
        let Some(output) = output_for(progress_bar, &source, ORE_EXTENSION).await? else {
            continue;
        };
        let mut ore_romfile = match chd_romfile.chd_type {
            ChdType::Dvd => {
                let ore_romfile = chd_romfile
                    .to_iso(progress_bar, &tmp_directory.path())
                    .await?
                    .to_ore(progress_bar, &output.path(), compression_algorithm, profile)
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
                    .to_ore(progress_bar, &output.path(), compression_algorithm, profile)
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
        let files = [&mut ore_romfile.romfile];
        let Some(mut leftovers) =
            place_output(&mut transaction, progress_bar, output.path(), files).await?
        else {
            continue;
        };
        ore_romfile
            .romfile
            .update(&mut transaction, progress_bar, romfile.id)
            .await?;
        update_romfile_parent(&mut transaction, romfile.id, None).await;
        leftovers.files.push(chd_romfile.romfile);
        // the cue sheet is in the ORE now
        if let Some(cue_rom) = cue_rom {
            let cue_romfile = romfiles_by_id.get(&cue_rom.romfile_id.unwrap()).unwrap();
            update_rom_romfile(&mut transaction, cue_rom.id, Some(romfile.id)).await;
            let released =
                release_romfiles(&mut transaction, progress_bar, vec![cue_romfile]).await?;
            leftovers.files.extend(released.files);
        }

        leftovers
            .commit_then_delete(transaction, progress_bar)
            .await?;
    }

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
        /// Holds the ORE until it is put in its place.
        _output: TempDir,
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
            _output,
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
/// romfile ID, that no other game uses. The ORE's romfile ID and those files
/// left over, with the title's ticket when the ORE holds it and their `folder`
/// once empty, for the caller to delete once committed.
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
    let romfile_ids: Vec<i64> = sources.iter().map(|(romfile_id, _)| *romfile_id).collect();
    let romfiles = find_romfiles_by_ids(transaction, &romfile_ids).await;
    let mut leftovers =
        release_romfiles(transaction, progress_bar, romfiles.iter().collect()).await?;
    // the title's ticket, when no ROM names it, goes too once the ORE holds
    // it, as extracting it writes it back; kept when the ORE was written without,
    // or when another game, which needs it too, uses the title's files
    if leftovers.files.len() == sources.len()
        && let Some(ticket) = folder.and_then(wux_rs::ticket_path)
        && !leftovers.files.iter().any(|file| file.path == ticket)
        && ore_rs::Reader::inspect(&ore_romfile.romfile.path)
            .is_ok_and(|reader| reader.ticket().is_some())
    {
        leftovers.files.push(CommonRomfile::from_path(&ticket)?);
    }
    leftovers.folder = folder.map(Path::to_path_buf);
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
