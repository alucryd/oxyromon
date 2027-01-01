mod delta;

use super::alloy::*;
use super::common::*;
use super::database::*;
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::prompt::*;
use super::util::*;
use anyhow::{Context, Result};
use clap::value_parser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use strum::{Display, EnumString};
use tempfile::TempPath;

#[derive(Clone, Copy, Display, EnumString, PartialEq, Eq)]
#[strum(serialize_all = "lowercase")]
pub enum PatchType {
    Alloy,
    Bps,
    Ips,
    Xdelta,
}

pub fn subcommand() -> Command {
    Command::new("import-patches")
        .about("Import patch files and alloy recipes into oxyromon")
        .arg(
            Arg::new("PATCHES")
                .help("Set the patch files or alloy recipes to import")
                .required(true)
                .num_args(1..)
                .index(1)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("NAME")
                .short('n')
                .long("name")
                .help("Customize patch names")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("FORCE")
                .short('f')
                .long("force")
                .help("Force import of already imported patch files")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("ROM")
                .long("rom")
                .help("Select the target ROM by id, skipping the prompts")
                .required(false)
                .num_args(1)
                .value_parser(value_parser!(i64)),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let patch_paths: Vec<&PathBuf> = matches.get_many::<PathBuf>("PATCHES").unwrap().collect();
    let name = matches.get_flag("NAME");
    let force = matches.get_flag("FORCE");
    let rom_id = matches.get_one::<i64>("ROM").copied();
    for patch_path in patch_paths {
        match parse_patch(patch_path).await? {
            Some(patch_format) => {
                import_patch(
                    connection,
                    progress_bar,
                    patch_path,
                    &patch_format,
                    name,
                    force,
                    rom_id,
                )
                .await?;
            }
            _ => {
                print_warning(progress_bar, "Unsupported patch format");
            }
        }
        print_separator(progress_bar);
    }
    Ok(())
}

pub async fn parse_patch<P: AsRef<Path>>(path: &P) -> Result<Option<PatchType>> {
    // TOML has no magic bytes to find it by; a stored recipe is numbered
    // after the base's other patches, as .toml1
    if is_recipe(path.as_ref()) || has_extension(path.as_ref(), ZIP_EXTENSION) {
        return Ok(Some(PatchType::Alloy));
    }
    let mimetype = get_mimetype(path).await?;
    Ok(match mimetype {
        Some(mimetype) => PatchType::from_str(mimetype.extension()).ok(),
        None => None,
    })
}

pub async fn import_patch<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    patch_path: &P,
    patch_format: &PatchType,
    name: bool,
    force: bool,
    rom_id: Option<i64>,
) -> Result<()> {
    if *patch_format == PatchType::Alloy {
        let mut path = patch_path.as_ref().to_owned();
        let directory;
        if has_extension(&path, ZIP_EXTENSION) {
            directory = create_tmp_directory(connection).await?;
            let root = directory.path().to_owned();
            path = tokio::task::spawn_blocking(move || payload::unpack(&path, &root)).await??;
        }
        return import_alloy(connection, progress_bar, &path, name, force, rom_id).await;
    }
    // When the target ROM is known it is used directly; otherwise the
    // interactive prompts pick it.
    match rom_id {
        Some(rom_id) => {
            let rom = find_rom_by_id_opt(connection, rom_id)
                .await
                .ok_or_else(|| anyhow::anyhow!("ROM with id {} not found", rom_id))?;
            do_import_patch(
                connection,
                progress_bar,
                patch_path,
                patch_format,
                None,
                Options { name, force },
                &rom,
            )
            .await
            .map(|_| ())
        }
        None => {
            let system = prompt_for_system(connection, None).await?;
            let games = find_full_games_by_system_id(connection, system.id).await;
            let game = match prompt_for_game(&games, None)? {
                Some(game) => game,
                None => {
                    print_skip(progress_bar, "Skipping patch");
                    return Ok(());
                }
            };
            let roms = find_roms_by_game_id_no_parents(connection, game.id).await;
            let rom = match prompt_for_rom(&roms, None)? {
                Some(rom) => rom,
                None => {
                    print_skip(progress_bar, "Skipping patch");
                    return Ok(());
                }
            };
            do_import_patch(
                connection,
                progress_bar,
                patch_path,
                patch_format,
                None,
                Options { name, force },
                rom,
            )
            .await
            .map(|_| ())
        }
    }
}

/// An alloy recipe, a patch of its first input's ROM, which it names, and
/// its output, a custom game of that ROM's system, built when it has no file
/// yet or its file is gone. `rom_id`, when given, must be that ROM. A recipe
/// skipped, as another under its name, leaves the output be.
async fn import_alloy<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    patch_path: &P,
    name: bool,
    force: bool,
    rom_id: Option<i64>,
) -> Result<()> {
    let mut recipe = open_recipe(patch_path.as_ref())?;
    let inputs = find_inputs(connection, &recipe).await?;
    let base = &inputs[0];
    if let Some(rom_id) = rom_id {
        let rom = find_rom_by_id_opt(connection, rom_id)
            .await
            .ok_or_else(|| anyhow::anyhow!("ROM with id {} not found", rom_id))?;
        if rom.sha1 != base.sha1 {
            anyhow::bail!(
                "Recipe \"{}\" is built on \"{}\", not \"{}\"",
                recipe.name,
                base.name,
                rom.name
            );
        }
    }
    // the output follows the recipe the collection keeps, never another
    if !do_import_patch(
        connection,
        progress_bar,
        patch_path,
        &PatchType::Alloy,
        Some(&mut recipe),
        Options { name, force },
        base,
    )
    .await?
    {
        return Ok(());
    }
    let game = find_game_by_id(connection, base.game_id).await;
    let system = find_system_by_id(connection, game.system_id).await;
    let output = create_output(connection, progress_bar, &recipe, base, &system).await?;
    if let Some(romfile_id) = output.romfile_id {
        let romfile = find_romfile_by_id(connection, romfile_id)
            .await
            .as_common(connection)
            .await?;
        if romfile.path.is_file() {
            print_skip(
                progress_bar,
                &format!("\"{}\" is already built", recipe.name),
            );
            return Ok(());
        }
        // its file is gone: unlinked, and built again
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" is missing, building it again",
                romfile.path.display()
            ),
        );
        delete_romfile_by_id(connection, romfile_id).await;
    }
    build(connection, progress_bar, &recipe, &inputs, &output, &system).await
}

struct Options {
    name: bool,
    force: bool,
}

/// The file of a patch already imported.
async fn find_stored(
    connection: &mut SqliteConnection,
    patch: Option<&crate::model::Patch>,
) -> Result<Option<CommonRomfile>> {
    let Some(patch) = patch else { return Ok(None) };
    let romfile = find_romfile_by_id(connection, patch.romfile_id).await;
    Ok(Some(romfile.as_common(connection).await?))
}

async fn do_import_patch<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    patch_path: &P,
    patch_format: &PatchType,
    mut recipe: Option<&mut alloy::Recipe>,
    Options { name, force }: Options,
    rom: &Rom,
) -> Result<bool> {
    let Some(patch_name) = choose_patch_name(progress_bar, patch_path.as_ref(), name)? else {
        return Ok(false);
    };

    let mut extension = match patch_format {
        PatchType::Alloy => TOML_EXTENSION,
        PatchType::Bps => BPS_EXTENSION,
        PatchType::Ips => IPS_EXTENSION,
        PatchType::Xdelta => XDELTA_EXTENSION,
    }
    .to_string();

    let existing_patches = find_patches_by_rom_id(connection, rom.id).await;
    // Stored recipes are named after the ROM, which need not be the
    // patch name. Rebuilding one in place must never move it to a new slot.
    if let Some(recipe) = recipe.as_mut() {
        let path = patch_path.as_ref().canonicalize()?;
        for patch in &existing_patches {
            let stored = find_romfile_by_id(connection, patch.romfile_id)
                .await
                .as_common(connection)
                .await?;
            if stored
                .path
                .canonicalize()
                .is_ok_and(|stored| stored == path)
            {
                payload::use_stored(recipe, &stored.path)?;
                return Ok(true);
            }
        }
    }
    let existing = existing_patches
        .iter()
        .find(|patch| patch.name == patch_name);
    let index = existing.map_or(existing_patches.len() as i64, |patch| patch.index);
    if index != 0 {
        extension = format!("{extension}{index}");
    }

    let game = find_game_by_id(connection, rom.game_id).await;
    let system = find_system_by_id(connection, game.system_id).await;
    let mut romfile_path = if game.sorting == Sorting::OneRegion as i64 {
        get_one_region_directory(connection, &system).await?
    } else {
        get_system_directory(connection, &system).await?
    };
    romfile_path = romfile_path.join(&rom.name).with_extension(extension);

    if let Some(patch) = existing
        && !force
    {
        print_skip(progress_bar, "Name already exists, skipping patch");
        if let Some(imported) = keep_patch(connection, patch_path.as_ref(), recipe, patch).await? {
            return Ok(imported);
        }
    } else {
        let old = find_stored(connection, existing).await?;
        let mut payload = payload::Import::prepare(
            connection,
            recipe.as_deref(),
            &romfile_path,
            existing.zip(old.as_ref()),
        )
        .await?;
        // the copies can be slow, so they are made before taking the write lock
        payload.stage(progress_bar).await?;
        let staged = stage_patch(progress_bar, patch_path.as_ref(), &romfile_path).await?;
        let mut transaction = begin_immediate_transaction(connection).await;
        // read again: another import may have replaced the patch meanwhile
        let old = find_stored(&mut transaction, existing).await?;
        let is_alloy = recipe.is_some();
        payload
            .check(
                &mut transaction,
                is_alloy,
                &romfile_path,
                existing.zip(old.as_ref()),
            )
            .await?;
        let size = match &staged {
            Some(staged) => staged.metadata()?.len(),
            None => romfile_path.metadata()?.len(),
        };
        let system_id = old.as_ref().map_or(Some(system.id), |old| old.system_id);
        let stored = CommonRomfile::from_path(&romfile_path)?.with_system(system_id);
        let path = stored.get_relative_path(&mut transaction).await?;
        let path = utf8_db_path(progress_bar, path)?;
        let romfile_id = if let Some(patch) = existing {
            update_romfile(&mut transaction, patch.romfile_id, path, size, system_id)
                .await
                .with_context(|| format!("Failed to store \"{path}\""))?;
            patch.romfile_id
        } else {
            let id = create_romfile(
                &mut transaction,
                path,
                size,
                RomfileType::Romfile,
                system_id,
            )
            .await
            .with_context(|| format!("Failed to store \"{path}\""))?;
            create_patch(&mut transaction, &patch_name, index, rom.id, id).await;
            id
        };
        payload
            .store(&mut transaction, romfile_id, system.id)
            .await?;
        // last before the commit: undone, as the rows are, if either fails
        // a payload can have thousands of files, on a network share maybe. Dropped in
        // there when it fails, the swap puts them back
        let (payload, mut swap) = tokio::task::spawn_blocking(move || {
            let mut swap = Swap::default();
            payload.swap(&mut swap)?;
            anyhow::Ok((payload, swap))
        })
        .await
        .context("Payload swap failed")??;
        if let Some(recipe) = recipe.as_mut() {
            payload::use_stored(recipe, &romfile_path)?;
        }
        let copied = staged.is_some();
        if let Some(old) = &old
            && (copied || old.path != romfile_path)
        {
            let directory = old.path.parent().context("A patch has a directory")?;
            swap.set_aside(&old.path, directory)?;
        }
        if let Some(staged) = staged {
            swap.place(staged, &romfile_path)?;
        }
        commit_transaction(transaction).await;
        let bar = progress_bar.clone();
        tokio::task::spawn_blocking(move || swap.keep(&bar))
            .await
            .context("Payload cleanup failed")?;
        // from here on the patch is imported, its deltas still to be rebuilt:
        // what cannot be deleted is left with a warning
        if let Err(error) = payload.clean(connection, progress_bar).await {
            print_warning(progress_bar, &format!("{error:#}"));
        }
        if copied
            && patch_path.as_ref().symlink_metadata().is_ok()
            && let Err(error) = remove_file(progress_bar, patch_path, true).await
        {
            print_warning(progress_bar, &format!("{error:#}"));
        }
    }

    // a recipe replacing a patch changes what later patches apply to, so
    // their deltas are rebuilt too; only binary patches have deltas
    let replaced = existing.filter(|_| force).map(|p| p.index);
    if (*patch_format != PatchType::Alloy || replaced.is_some())
        && let Err(error) = delta::refresh(connection, progress_bar, rom, system.id, replaced).await
    {
        print_warning(
            progress_bar,
            &format!("Kept the original patch, but could not build its delta: {error:#}"),
        );
    }
    Ok(true)
}

/// Copies the patch at `patch_path` beside its place, `romfile_path`. None when
/// it is there already.
async fn stage_patch(
    progress_bar: &ProgressBar,
    patch_path: &Path,
    romfile_path: &Path,
) -> Result<Option<TempPath>> {
    if paths_refer_to_same_file(patch_path, romfile_path) {
        return Ok(None);
    }
    print_action(
        progress_bar,
        &format!("Moving to \"{}\"", romfile_path.display()),
    );
    let directory = romfile_path.parent().context("A patch has a directory")?;
    let staged = create_part_file(directory)?.into_temp_path();
    copy_file(progress_bar, &patch_path, &staged, true).await?;
    Ok(Some(staged))
}

/// The patch's name, asked for or its file's. None when none is given.
fn choose_patch_name(
    progress_bar: &ProgressBar,
    patch_path: &Path,
    ask: bool,
) -> Result<Option<String>> {
    Ok(match ask {
        true => match editor("Please enter a name for the patch")? {
            Some(name) => Some(name),
            None => {
                print_skip(progress_bar, "Skipping patch");
                None
            }
        },
        // the patch name is stored in the database as text: a lossy
        // stand-in would name a different patch
        false => Some(
            patch_path
                .file_stem()
                .and_then(OsStr::to_str)
                .map(str::to_owned)
                .with_context(|| {
                    format!("Patch name \"{}\" is not valid UTF-8", patch_path.display())
                })?,
        ),
    })
}

/// Keep `patch`, stored under the name of the one at `patch_path`. None when
/// they are the same and its delta is still to be built, else whether the
/// import counts as done.
async fn keep_patch(
    connection: &mut SqliteConnection,
    patch_path: &Path,
    recipe: Option<&mut alloy::Recipe>,
    patch: &super::model::Patch,
) -> Result<Option<bool>> {
    // the patch kept is this one when their bytes are the same
    let kept = find_romfile_by_id(connection, patch.romfile_id)
        .await
        .as_common(connection)
        .await?;
    let same = matches!(
        (std::fs::read(&kept.path), std::fs::read(patch_path)),
        (Ok(kept), Ok(new)) if kept == new
    );
    // Retry an earlier conversion that lacked its source.
    if !same {
        return Ok(Some(false));
    }
    if let Some(recipe) = recipe {
        // A duplicate rebuilds from the collection's files, never
        // another payload supplied with identical TOML.
        payload::use_stored(recipe, &kept.path)?;
        return Ok(Some(true));
    }
    if let Some(child) = delta::companion(connection, patch).await
        && child.as_common(connection).await?.path.is_file()
    {
        return Ok(Some(true));
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
