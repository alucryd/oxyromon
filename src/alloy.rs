//! Alloys: games built from other games' files by a recipe, undubs and
//! translations, through the `alloy` crate. A recipe is imported as a patch
//! of its first input's ROM, its output as a custom game of that ROM's
//! system, built at once when every input is in the collection.

pub mod payload;

use super::archive::*;
use super::common::*;
use super::config::*;
use super::database::*;
use super::import_dats::import_dat_into;
use super::import_roms::{UnattendedMode, import_rom};
use super::mimetype::*;
use super::model::*;
use super::ore::{
    OreCompressionAlgorithm, OreProfile, StoreSink, cartridge_platform, store_settings_system_id,
};
use super::progress::*;
use super::util::*;
use alloy::Recipe;
use anyhow::{Context, Result, anyhow, bail};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::str::FromStr;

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

/// Each input's image, read in place when it is a file or an ORE, or
/// extracted to `tmp_directory` from its archive.
async fn sources(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    inputs: &[Rom],
    tmp_directory: &Path,
) -> Result<Vec<Source>> {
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
    Ok(sources)
}

/// The inputs opened, and their images' sizes, with the recipe's payload.
fn open_sources(
    sources: Vec<Source>,
    recipe: &Recipe,
) -> alloy::Result<(alloy::Sources<'static>, Vec<u64>)> {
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
    let sources = alloy::Sources {
        inputs: readers,
        payload: recipe.payload.clone(),
    };
    Ok((sources, lens))
}

/// The bytes the recipe's output pins, which a build reads.
fn output_size(recipe: &Recipe) -> u64 {
    recipe
        .output
        .as_ref()
        .and_then(|output| output.size)
        .unwrap_or(0)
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
    let sources = sources(connection, progress_bar, inputs, tmp_directory).await?;
    print_action(progress_bar, &format!("Building \"{}\"", recipe.name));
    // An image recipe alone reads no file, and needs no key
    let edits = recipe.ops.is_empty()
        || recipe
            .ops
            .iter()
            .any(|op| !matches!(op, alloy::Op::Image { .. }));
    let platform = recipe.platform.as_str();
    let keys = match platform {
        "wii" | "wiiu" if edits => super::ore::load_wii_keys()?,
        _ => Vec::new(),
    };
    let switch_keys = match platform {
        "switch" if edits => Some(super::nsz::load_alloy_keys()?),
        _ => None,
    };
    let scratch = tmp_directory.to_owned();
    let (recipe_, output_) = (recipe.clone(), output.to_owned());
    run_blocking(progress_bar, output_size(recipe), move |progress| {
        let (mut sources, lens) = open_sources(sources, &recipe_)?;
        let layout = alloy::layout_with_options(
            &recipe_,
            &mut sources,
            &lens,
            &mut |_| {},
            alloy::Options {
                wii_keys: &keys,
                wiiu_keys: &keys,
                switch_keys: switch_keys.as_ref(),
                scratch_dir: Some(&scratch),
            },
        )?;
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

/// Builds `recipe` from `inputs` and imports it into `system` as `output`:
/// a thin ORE written straight into the system's store when the system
/// keeps one and its base is an ORE, the image never written out; an image
/// imported as any ROM otherwise.
pub async fn build(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    recipe: &Recipe,
    inputs: &[Rom],
    output: &Rom,
    system: &System,
) -> Result<()> {
    let tmp_directory = create_tmp_directory(connection).await?;
    if let Some(sink) = thin_sink(connection, recipe, system, &inputs[0]).await? {
        build_thin(
            connection,
            progress_bar,
            recipe,
            inputs,
            output,
            system,
            sink,
            tmp_directory.path(),
        )
        .await?;
        compute_system_completion(connection, progress_bar, system).await?;
        print_success(progress_bar, &format!("Built \"{}\"", recipe.name));
        return Ok(());
    }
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
    let (_, game_ids) = import_rom(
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
    // as import-roms does, and when the output is refused too: the game's
    // own file may be gone
    compute_system_completion(connection, progress_bar, system).await?;
    // the output goes with the temporary directory
    if game_ids.is_empty() {
        bail!("\"{}\" was built but could not be imported", recipe.name);
    }
    print_success(progress_bar, &format!("Built \"{}\"", recipe.name));
    Ok(())
}

/// Whether ore-rs writes `recipe`'s output into a store from a stream: a
/// ROM of a system naming a cartridge or a floppy ore-rs takes whole, or,
/// whatever the system, a 3DS, DS, GameCube, PS2 or PSP build. A Vita card, which
/// ore-rs reads only from a file, a Switch dump or a disc an image recipe
/// patches, is built and imported as an image.
pub fn streams(recipe: &Recipe, system: &System) -> bool {
    match cartridge_platform(system) {
        Some(platform) => {
            ore_rs::CARTRIDGE_PLATFORMS.contains(&platform)
                || ore_rs::FLOPPY_PLATFORMS.contains(&platform)
        }
        None => alloy::builder(recipe).is_ok_and(|builder| {
            matches!(builder.name.as_str(), "ctr" | "ntr" | "gcm" | "iso9660")
        }),
    }
}

/// The system's store sink, when the output goes into it: ore-rs streams
/// it, the system keeps a store and the base is an ORE, as the system's
/// games then are.
async fn thin_sink(
    connection: &mut SqliteConnection,
    recipe: &Recipe,
    system: &System,
    base: &Rom,
) -> Result<Option<StoreSink>> {
    if !streams(recipe, system) {
        return Ok(None);
    }
    let Some(romfile_id) = base.romfile_id else {
        return Ok(None);
    };
    let romfile = find_romfile_by_id(connection, romfile_id).await;
    if !has_extension(Path::new(&romfile.path), ORE_EXTENSION) {
        return Ok(None);
    }
    StoreSink::open(connection, system).await
}

/// Build `recipe` into `sink`'s store as the thin ORE of `output`, named
/// after its game, in the system's directory, then link it to `output`.
/// The image is read from the inputs as the store writer reads it and
/// checked against the recipe's pin before the ORE is finished: a build
/// that fails commits nothing.
#[allow(clippy::too_many_arguments)]
async fn build_thin(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    recipe: &Recipe,
    inputs: &[Rom],
    output: &Rom,
    system: &System,
    mut sink: StoreSink,
    tmp_directory: &Path,
) -> Result<()> {
    // none recognises the card by its header
    let platform = cartridge_platform(system);
    let compression_algorithm = OreCompressionAlgorithm::from_str(
        &get_string(connection, "ORE_COMPRESSION_ALGORITHM", Some(system.id))
            .await
            .unwrap(),
    )
    .unwrap();
    let settings_id = store_settings_system_id(connection, system).await?;
    let profile = OreProfile::from_str(
        &get_string(connection, "ORE_PROFILE", Some(settings_id))
            .await
            .unwrap(),
    )
    .unwrap();
    let options = ore_rs::Options {
        profile: (&profile).into(),
        codec: match compression_algorithm {
            // as a file of it would take, the system or else the recipe
            // naming the cartridge
            OreCompressionAlgorithm::Auto => {
                ore_rs::codec_for(platform.or(Some(recipe.platform.as_str())))
            }
            OreCompressionAlgorithm::Zstd => ore_rs::Codec::Zstd,
            OreCompressionAlgorithm::Lzma2 => ore_rs::Codec::Lzma2,
        },
        platform,
        ..Default::default()
    };
    let path = get_system_directory(connection, system)
        .await?
        .join(format!("{}.{ORE_EXTENSION}", recipe.name));
    // a system sharing the directory may hold a game of that name: its file
    // is not written over, which a store commit would do. A file no row
    // tracks, a build's that failed to link, is
    if let Some(romfile) = find_romfile_by_file(connection, Some(system.id), &path).await? {
        bail!(
            "\"{}\" is already the file of another ROM (romfile {})",
            path.display(),
            romfile.id
        );
    }

    let sources = sources(connection, progress_bar, inputs, tmp_directory).await?;
    print_action(progress_bar, &format!("Building \"{}\"", recipe.name));
    let (recipe_, name, path_) = (recipe.clone(), output.name.clone(), path.clone());
    sink.write(
        progress_bar,
        output_size(recipe),
        options,
        move |batch, options, progress| {
            let (mut sources, lens) = open_sources(sources, &recipe_)?;
            let layout = alloy::layout(&recipe_, &mut sources, &lens, &mut |_| {})?;
            let check = |size, crc32: u32, sha1: [u8; 20]| {
                let hashes = alloy::Hashes {
                    size,
                    crc32: format!("{crc32:08x}"),
                    sha1: sha1.iter().map(|byte| format!("{byte:02x}")).collect(),
                };
                alloy::check_output(&recipe_, &hashes)
                    .map_err(|error| ore_rs::Error::Corrupt(error.to_string()))
            };
            batch.compress_source(
                &mut alloy::Image::new(&layout, sources),
                &name,
                &path_,
                options,
                &check,
                progress,
            )?;
            Ok(())
        },
    )
    .await
    .with_context(|| format!("Failed to build \"{}\"", recipe.name))?;
    sink.commit(progress_bar).await?;
    stop_action(progress_bar);

    // A failure from here leaves the ORE in place but unlinked: importing the
    // recipe again builds over it, and import-roms on the ORE links it
    // (test_alloy_thin_orphan)
    let mut transaction = begin_immediate_transaction(connection).await;
    let romfile_id = CommonRomfile::from_path(&path)?
        .create(
            &mut transaction,
            progress_bar,
            RomfileType::Romfile,
            Some(system.id),
        )
        .await?;
    update_rom_romfile(&mut transaction, output.id, Some(romfile_id)).await;
    commit_transaction(transaction).await;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
