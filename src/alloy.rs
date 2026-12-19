//! Alloys: games built from other games' files by a recipe, undubs and
//! translations, through the `alloy` crate. A recipe is imported as a patch
//! of its first input's ROM, its output as a custom game of that ROM's
//! system, built at once when every input is in the collection.

pub mod payload;

use super::archive::*;
use super::common::*;
use super::database::*;
use super::import_dats::import_dat_into;
use super::import_roms::{UnattendedMode, import_rom};
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::util::*;
use alloy::Recipe;
use anyhow::{Context, Result, anyhow, bail};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub const TOML_EXTENSION: &str = "toml";

/// Whether a patch's file is an alloy recipe: `.toml`, then `.toml1`, … as
/// a ROM's later patches are numbered. Its extension alone, which is bytes
/// on Unix: a directory whose name is not UTF-8 still has its recipes.
pub fn is_recipe(path: &Path) -> bool {
    path.extension()
        .unwrap_or_default()
        .as_encoded_bytes()
        .to_ascii_lowercase()
        .strip_prefix(TOML_EXTENSION.as_bytes())
        .is_some_and(|index| index.iter().all(u8::is_ascii_digit))
}

/// A recipe oxyromon can import: it pins its output and
/// asks for a builder this oxyromon has.
pub fn open_recipe(path: &Path) -> Result<Recipe> {
    let recipe = Recipe::open(path)
        .with_context(|| format!("Failed to read recipe \"{}\"", path.display()))?;
    for name in [
        recipe.name.as_str(),
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default(),
    ] {
        if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\', ':']) {
            bail!("Invalid recipe name: {name}");
        }
    }
    match &recipe.output {
        Some(output) if output.size.is_some() => {}
        _ => bail!(
            "Recipe \"{}\" has no [output] sha1 and size: compile it with alloyrs first",
            recipe.name
        ),
    }
    alloy::builder(&recipe)?;
    Ok(recipe)
}

/// Each of the recipe's inputs as a ROM in the collection, in its order.
pub async fn find_inputs(connection: &mut SqliteConnection, recipe: &Recipe) -> Result<Vec<Rom>> {
    let mut roms = Vec::new();
    for (i, input) in recipe.inputs.iter().enumerate() {
        let sha1 = input.sha1.to_lowercase();
        let rom = find_roms_with_romfile_by_sha1(connection, &sha1)
            .await
            .into_iter()
            .next()
            .ok_or_else(|| {
                anyhow!(
                    "Input {} of \"{}\" ({}) is not in the collection",
                    i + 1,
                    recipe.name,
                    input.name.as_deref().unwrap_or(&sha1)
                )
            })?;
        roms.push(rom);
    }
    Ok(roms)
}

/// The recipe's output as a custom game of `system`, its ROM named as the
/// recipe with the base's extension; its row, whether it has a file yet or
/// not.
pub async fn create_output(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    recipe: &Recipe,
    base: &Rom,
    system: &System,
) -> Result<Rom> {
    // open_recipe refuses a recipe without both
    let output = recipe
        .output
        .as_ref()
        .context("Recipe without an [output]")?;
    let size = output.size.context("Recipe without an [output] size")?;
    let name = match Path::new(&base.name).extension() {
        Some(extension) => format!("{}.{}", recipe.name, extension.to_string_lossy()),
        None => recipe.name.clone(),
    };
    let datfile_xml = DatfileXml {
        system: SystemXml::default(),
        build: None,
        games: vec![GameXml {
            name: recipe.name.clone(),
            description: recipe.name.clone(),
            comment: None,
            categories: Vec::new(),
            serials: Vec::new(),
            version: None,
            cloneof: None,
            romof: None,
            isdevice: false,
            isbios: false,
            roms: vec![RomXml {
                name,
                merge: None,
                size: size as i64,
                crc: output.crc32.as_ref().map(|crc| crc.to_lowercase()),
                md5: None,
                sha1: Some(output.sha1.to_lowercase()),
                status: None,
            }],
            disks: Vec::new(),
        }],
        machines: Vec::new(),
    };
    import_dat_into(connection, progress_bar, &datfile_xml, &system.name).await?;
    // LIKE matches more than the name, and an official game of that name is
    // left as it is: the output is the game of that name whose ROM it pins
    let sha1 = output.sha1.to_lowercase();
    for game in find_games_by_name_and_system_id(connection, &recipe.name, system.id).await {
        if game.name != recipe.name {
            continue;
        }
        if let Some(rom) = find_roms_by_game_id_no_parents(connection, game.id)
            .await
            .into_iter()
            .find(|rom| rom.sha1.as_deref() == Some(sha1.as_str()))
        {
            return Ok(rom);
        }
    }
    bail!(
        "Another game of \"{}\" is in the way of the recipe's output",
        recipe.name
    )
}

/// Every imported recipe's name and its inputs' SHA-1s.
pub async fn imported_recipes(connection: &mut SqliteConnection) -> Vec<(String, Vec<String>)> {
    let mut recipes = Vec::new();
    for romfile in find_romfiles(connection).await {
        if romfile.romfile_type == RomfileType::Patch as i64 || !is_recipe(Path::new(&romfile.path))
        {
            continue;
        }
        let Ok(common) = romfile.as_common(connection).await else {
            continue;
        };
        if let Ok(recipe) = Recipe::open(&common.path) {
            let sha1s = recipe
                .inputs
                .iter()
                .map(|input| input.sha1.to_lowercase())
                .collect();
            recipes.push((recipe.name, sha1s));
        }
    }
    recipes
}

/// Warns of each of `recipes` a ROM of `romfile_id` is an input of, about to
/// lose its file: it can no longer be built.
pub async fn warn_unbuildable(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    recipes: &[(String, Vec<String>)],
    romfile_id: i64,
) {
    if recipes.is_empty() {
        return;
    }
    for rom in find_roms_by_romfile_id(connection, romfile_id).await {
        let Some(sha1) = &rom.sha1 else {
            continue;
        };
        for (name, sha1s) in recipes {
            if sha1s.contains(sha1) {
                print_warning(
                    progress_bar,
                    &format!(
                        "\"{}\" is an input of \"{}\", which can no longer be built",
                        rom.name, name
                    ),
                );
            }
        }
    }
}

/// An input's image, read in place, or extracted to `tmp` from an archive.
enum Source {
    File(PathBuf),
    Ore(PathBuf),
}

/// Build and verify without changing the collection. check-roms uses the
/// pinned output to detect even a same-size edit to a payload file.
async fn render(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    recipe: &Recipe,
    inputs: &[Rom],
    tmp_directory: &Path,
    output: &Path,
) -> Result<()> {
    let mut sources = Vec::new();
    for (i, rom) in inputs.iter().enumerate() {
        let romfile = find_romfile_by_id(connection, rom.romfile_id.unwrap())
            .await
            .as_common(connection)
            .await?;
        let extension = romfile
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_lowercase();
        sources.push(match extension.as_str() {
            ORE_EXTENSION => Source::Ore(romfile.path),
            ZIP_EXTENSION | SEVENZIP_EXTENSION => {
                let archive = romfile
                    .as_archive(progress_bar, Some(rom))
                    .await?
                    .into_iter()
                    .next()
                    .with_context(|| format!("\"{}\" is not in its archive", rom.name))?;
                // a folder each, as two archives may hold files of one name
                let directory = tmp_directory.join(i.to_string());
                create_directory(progress_bar, &directory, true).await?;
                Source::File(archive.to_common(progress_bar, &directory).await?.path)
            }
            _ => Source::File(romfile.path),
        });
    }

    print_action(progress_bar, &format!("Building \"{}\"", recipe.name));
    let length = recipe
        .output
        .as_ref()
        .and_then(|output| output.size)
        .unwrap_or(0);
    let (recipe_, output_) = (recipe.clone(), output.to_owned());
    run_blocking(progress_bar, length, move |progress| {
        let mut lens = Vec::new();
        let mut readers: Vec<Box<dyn alloy::layout::ReadSeek>> = Vec::new();
        for source in sources {
            match source {
                Source::File(path) => {
                    let file = File::open(&path)?;
                    lens.push(file.metadata()?.len());
                    readers.push(Box::new(BufReader::new(file)));
                }
                Source::Ore(path) => {
                    let (reader, len) = super::ore::disc_stream(&path)
                        .map_err(|e| alloy::Error::Io(std::io::Error::other(format!("{e:#}"))))?;
                    lens.push(len);
                    readers.push(Box::new(reader));
                }
            }
        }
        let mut sources = alloy::Sources {
            inputs: readers,
            payload: recipe_.payload.clone(),
        };
        let layout = alloy::layout(&recipe_, &mut sources, &lens, &mut |_| {})?;
        alloy::layout::write(
            &layout,
            &mut sources,
            &output_,
            &|hashes| alloy::check_output(&recipe_, hashes),
            progress,
        )
    })
    .await
    .with_context(|| format!("Failed to build \"{}\"", recipe.name))?;
    Ok(())
}

/// Check the payload recipes of the selected `roms`, each rebuilt and its
/// output checked against its pin: a recipe that fails is reported and the
/// others still checked. Returns how many failed.
pub async fn check_payloads(
    connection: &mut SqliteConnection,
    bar: &ProgressBar,
    system: &System,
    roms: &[Rom],
) -> Result<usize> {
    // the selected ROMs' recipes, by their links, so that no other recipe
    // is opened
    let mut selected = std::collections::HashSet::new();
    for rom in roms {
        selected.extend(
            find_patches_by_rom_id(connection, rom.id)
                .await
                .into_iter()
                .map(|link| link.romfile_id),
        );
    }
    let patches = find_patch_romfiles_by_system_id(connection, system.id).await;
    let mut failed = 0;
    for patch in &patches {
        if patch.romfile_type == RomfileType::Patch as i64
            || !selected.contains(&patch.id)
            || !is_recipe(Path::new(&patch.path))
        {
            continue;
        }
        if let Err(error) = check_payload(connection, bar, patch, &patches).await {
            failed += 1;
            print_error(bar, &format!("{error:#}"));
        }
    }
    Ok(failed)
}

/// Check the recipe `patch`, its payload files among `patches`.
async fn check_payload(
    connection: &mut SqliteConnection,
    bar: &ProgressBar,
    patch: &Romfile,
    patches: &[Romfile],
) -> Result<()> {
    let path = patch.as_common(connection).await?.path;
    let mut recipe = open_recipe(&path)?;
    payload::use_stored(&mut recipe, &path)?;
    let root = payload::folder(&path);
    let mut has_files = false;
    for child in patches
        .iter()
        .filter(|file| file.parent_id == Some(patch.id))
    {
        has_files = true;
        let file = child.as_common(connection).await?;
        payload::validate(&root, file.path.strip_prefix(&root)?)?;
        if !file.path.is_file() || file.path.metadata()?.len() != child.size as u64 {
            bail!("Missing or changed payload file: {}", file.path.display());
        }
    }
    if !has_files {
        return Ok(());
    }
    let inputs = find_inputs(connection, &recipe).await?;
    let tmp = create_tmp_directory(connection).await?;
    render(
        connection,
        bar,
        &recipe,
        &inputs,
        tmp.path(),
        &tmp.path().join("check"),
    )
    .await
}

/// Builds `recipe` from `inputs` and imports it into `system` as `output`.
pub async fn build(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    recipe: &Recipe,
    inputs: &[Rom],
    output: &Rom,
    system: &System,
) -> Result<()> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let output = tmp_directory.path().join(&output.name);
    render(
        connection,
        progress_bar,
        recipe,
        inputs,
        tmp_directory.path(),
        &output,
    )
    .await?;
    import_rom(
        connection,
        progress_bar,
        &Some(system),
        &None,
        &output,
        false,
        false,
        false,
        UnattendedMode::First,
        false,
    )
    .await?;
    // as import-roms does once its files are in
    compute_system_completion(connection, progress_bar, system).await?;
    print_success(progress_bar, &format!("Built \"{}\"", recipe.name));
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
