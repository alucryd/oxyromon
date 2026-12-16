//! Alloys, part of oxyROMon: games built from other games' files by a
//! recipe, as undubs, translations and mod packs are.
//!
//! A recipe names its inputs by their DAT hashes, and says which of their
//! files go where in the first's file tree. A builder, one per platform and
//! versioned, lays the tree out as the platform's image: a [`Layout`] of
//! ranges of the inputs and the bytes no input has, the same on any machine
//! for the same inputs. Written out, it is the image.
//!
//! ```no_run
//! use std::path::Path;
//!
//! let recipe = alloy::Recipe::open(Path::new("Game (Europe) (Undub).toml")).unwrap();
//! let inputs = [Path::new("Game (Europe).3ds"), Path::new("Game (Japan).3ds")];
//! let hashes =
//!     alloy::compile(&recipe, &inputs, Path::new("Game (Europe) (Undub).3ds"), &mut |_| {})
//!         .unwrap();
//! println!("{}", hashes.sha1);
//! ```

pub mod ctr;
mod error;
pub mod layout;
pub mod recipe;
pub mod tree;

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub use error::{Error, Result};
pub use layout::{Extent, Hashes, Layout, Sources};
pub use recipe::{Builder, Op, Recipe};

/// The builders this crate has, by platform: its name, and its versions.
const BUILDERS: &[(&str, &str, &[u32])] = &[("3ds", "ctr", &[ctr::v1::VERSION])];

/// The builder `recipe` asks for, or the latest for its platform.
pub fn builder(recipe: &Recipe) -> Result<Builder> {
    let &(_, name, versions) = BUILDERS
        .iter()
        .find(|(platform, ..)| *platform == recipe.platform)
        .ok_or_else(|| Error::Unsupported(format!("no builder for \"{}\"", recipe.platform)))?;
    match &recipe.builder {
        None => Ok(Builder {
            name: name.into(),
            version: *versions.last().unwrap(),
        }),
        Some(builder) if builder.name == name && versions.contains(&builder.version) => {
            Ok(builder.clone())
        }
        Some(builder) => Err(Error::Unsupported(format!(
            "builder {} {} for \"{}\"",
            builder.name, builder.version, recipe.platform
        ))),
    }
}

/// The image `recipe` makes from `sources`, whose images are `lens` long,
/// `progress` called with the bytes the builder reads to hash.
pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    if sources.inputs.len() != recipe.inputs.len() || lens.len() != recipe.inputs.len() {
        return Err(Error::Recipe(format!(
            "{} inputs, of {}",
            sources.inputs.len(),
            recipe.inputs.len()
        )));
    }
    let builder = builder(recipe)?;
    match (builder.name.as_str(), builder.version) {
        ("ctr", 1) => ctr::v1::layout(recipe, sources, lens, progress),
        _ => unreachable!("every builder in BUILDERS"),
    }
}

/// Whether `hashes` are what `recipe` says it gives, when it says.
pub fn check_output(recipe: &Recipe, hashes: &Hashes) -> Result<()> {
    let Some(output) = &recipe.output else {
        return Ok(());
    };
    let size = output.size.is_none_or(|size| size == hashes.size);
    let crc32 = output
        .crc32
        .as_ref()
        .is_none_or(|crc| crc.eq_ignore_ascii_case(&hashes.crc32));
    if !size || !crc32 || !output.sha1.eq_ignore_ascii_case(&hashes.sha1) {
        return Err(Error::WrongSource(format!(
            "gave sha1 {}, the recipe says {}: another dump of an input, or a builder bug",
            hashes.sha1, output.sha1
        )));
    }
    Ok(())
}

/// Compile `recipe` from `inputs`, its inputs' images in its order, to
/// `output`, through `<output>.part`. `progress` is called with the bytes
/// hashed, then with those written. The inputs are not checked against the
/// recipe's hashes: the caller found them by those.
pub fn compile(
    recipe: &Recipe,
    inputs: &[&Path],
    output: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<Hashes> {
    let mut lens = Vec::new();
    let mut sources = Sources {
        inputs: Vec::new(),
        payload: recipe.payload.clone(),
    };
    for input in inputs {
        let file = File::open(input)?;
        lens.push(file.metadata()?.len());
        sources.inputs.push(Box::new(BufReader::new(file)));
    }
    let layout = layout(recipe, &mut sources, &lens, progress)?;
    let hashes = layout::write(&layout, &mut sources, output, progress)?;
    check_output(recipe, &hashes)?;
    Ok(hashes)
}
