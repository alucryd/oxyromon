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

#[cfg(feature = "convert")]
pub mod convert;
pub mod ctr;
pub mod delta;
mod diff;
mod error;
mod fst;
pub mod gamecube;
#[allow(dead_code, unused_imports)]
#[path = "gcwii/lib.rs"]
mod gcwii;
pub mod hac;
pub mod iso9660;
pub mod layout;
pub mod nds;
pub mod psv;
pub mod recipe;
mod space;
#[allow(dead_code, unused_imports)]
#[path = "switch/lib.rs"]
mod switch;
pub mod tree;
#[allow(dead_code, unused_imports)]
#[path = "vita/lib.rs"]
mod vita;
pub mod wii;
#[allow(dead_code, unused_imports)]
#[path = "wiiu/lib.rs"]
mod wiiu;
pub mod wup;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub use diff::diff;
pub use error::{Error, Result};
pub use layout::{Extent, Hashes, Image, Layout, Sources};
pub use recipe::{Builder, Op, Recipe};

/// Inputs supplied by the caller, never by a recipe.
#[derive(Default, Clone, Copy)]
pub struct Options<'a> {
    pub wii_keys: &'a [[u8; 16]],
    /// Disc keys and the Wii U common key, in any order.
    pub wiiu_keys: &'a [[u8; 16]],
    /// The console's keys and any title keys, for NSPs and XCIs.
    pub switch_keys: Option<&'a hac::Keys>,
    /// Where to stage encrypted blocks. Defaults to the system temporary directory.
    pub scratch_dir: Option<&'a Path>,
}

impl Options<'_> {
    fn scratch_file(&self) -> Result<File> {
        Ok(match self.scratch_dir {
            Some(dir) => tempfile::tempfile_in(dir)?,
            None => tempfile::tempfile()?,
        })
    }
}

struct Context<'a> {
    options: Options<'a>,
    scratch: Option<File>,
}

/// Called with each input's files and the sources their offsets are in.
type WithTrees<'a> = dyn FnMut(&[tree::Tree], &mut Sources) -> Result<()> + 'a;

/// What a builder is: the layout of a recipe's image from its sources.
type Build = fn(&Recipe, &mut Sources, &[u64], &mut dyn FnMut(u64), &mut Context) -> Result<Layout>;

/// Every builder this crate has, its versions oldest first: the one place a
/// version is added.
const BUILDERS: &[(&str, &str, u32, Build)] = &[
    ("ps2", "iso9660", iso9660::v1::VERSION, |r, s, l, p, _| {
        iso9660::v1::layout(r, s, l, p)
    }),
    ("psp", "iso9660", iso9660::v1::VERSION, |r, s, l, p, _| {
        iso9660::v1::layout(r, s, l, p)
    }),
    ("wii", "wii", wii::v1::VERSION, wii::v1::layout),
    ("switch", "hac", hac::v1::VERSION, hac::v1::layout),
    ("wiiu", "wup", wup::v1::VERSION, wup::v1::layout),
    ("vita", "psv", psv::v1::VERSION, |r, s, l, p, _| {
        psv::v1::layout(r, s, l, p)
    }),
    ("3ds", "ctr", ctr::v1::VERSION, |r, s, l, p, _| {
        ctr::v1::layout(r, s, l, p)
    }),
    ("nds", "ntr", nds::v1::VERSION, |r, s, l, p, _| {
        nds::v1::layout(r, s, l, p)
    }),
    ("gamecube", "gcm", gamecube::v1::VERSION, |r, s, l, p, _| {
        gamecube::v1::layout(r, s, l, p)
    }),
];

fn image_only(recipe: &Recipe) -> bool {
    !recipe.ops.is_empty() && recipe.ops.iter().all(|op| matches!(op, Op::Image { .. }))
}

/// The builder `recipe` asks for, or the latest for its platform, and how it
/// builds.
fn find(recipe: &Recipe) -> Result<(Builder, Build)> {
    let mut builders = BUILDERS
        .iter()
        .filter(|(platform, ..)| *platform == recipe.platform)
        .peekable();
    if image_only(recipe)
        && !recipe.platform.is_empty()
        && recipe.platform.bytes().all(|b| b.is_ascii_alphanumeric())
        && recipe.builder.as_ref().map_or_else(
            || builders.peek().is_none(),
            |b| b.name == "image" && b.version == 1,
        )
    {
        return Ok((
            Builder {
                name: "image".into(),
                version: 1,
            },
            |r, s, l, p, _| delta::image(r, s, l, p),
        ));
    }
    if builders.peek().is_none() {
        return Err(Error::Unsupported(format!(
            "no builder for \"{}\"",
            recipe.platform
        )));
    }
    let found = match &recipe.builder {
        None => builders.last(),
        Some(wanted) => builders
            .find(|&&(_, name, version, _)| name == wanted.name && version == wanted.version),
    };
    match found {
        Some(&(_, name, version, build)) => Ok((
            Builder {
                name: name.into(),
                version,
            },
            if image_only(recipe) {
                |r, s, l, p, _| delta::image(r, s, l, p)
            } else {
                build
            },
        )),
        None => {
            let wanted = recipe.builder.as_ref().unwrap();
            Err(Error::Unsupported(format!(
                "builder {} {} for \"{}\"",
                wanted.name, wanted.version, recipe.platform
            )))
        }
    }
}

/// The builder `recipe` asks for, or the latest for its platform.
pub fn builder(recipe: &Recipe) -> Result<Builder> {
    find(recipe).map(|(builder, _)| builder)
}

/// The image `recipe` makes from `sources`, whose images are `lens` long,
/// `progress` called with the bytes the builder reads to hash.
pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    layout_with_options(recipe, sources, lens, progress, Options::default())
}

/// Build with local keys and scratch storage. Changed Wii, Wii U and Switch
/// blocks are held in an anonymous file appended to `sources.inputs` for the layout
/// to read.
pub fn layout_with_options(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
    options: Options,
) -> Result<Layout> {
    if recipe.inputs.is_empty()
        || sources.inputs.len() != recipe.inputs.len()
        || lens.len() != recipe.inputs.len()
    {
        return Err(Error::Recipe(format!(
            "{} inputs, of {}",
            sources.inputs.len(),
            recipe.inputs.len()
        )));
    }
    let (_, build) = find(recipe)?;
    let mut context = Context {
        options,
        scratch: None,
    };
    let layout =
        if recipe.ops.iter().any(|op| matches!(op, Op::Image { .. })) && !image_only(recipe) {
            delta::build(recipe, sources, lens, progress, build, &mut context)
        } else {
            build(recipe, sources, lens, progress, &mut context)
        }?;
    if let Some(file) = context.scratch {
        sources.inputs.push(Box::new(file));
    }
    Ok(layout)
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

/// The images at `inputs`, and their lengths.
fn open(inputs: &[&Path], payload: Option<PathBuf>) -> Result<(Sources<'static>, Vec<u64>)> {
    let mut lens = Vec::new();
    let mut sources = Sources {
        inputs: Vec::new(),
        payload,
    };
    for input in inputs {
        let file = File::open(input)?;
        lens.push(file.metadata()?.len());
        sources.inputs.push(Box::new(BufReader::new(file)));
    }
    Ok((sources, lens))
}

/// Compile `recipe` from `inputs`, its inputs' images in its order, to
/// `output`, through `<output>.part`, renamed into place only once its hashes
/// are what the recipe says. `progress` is called with the inputs' bytes
/// in proportion to the output written, adding up to the inputs' sizes; the
/// builder's hashing before it goes unreported: call [`layout`] and
/// [`layout::write`] to report both phases on their own. The
/// inputs are not checked against the recipe's hashes: the caller found
/// them by those.
pub fn compile(
    recipe: &Recipe,
    inputs: &[&Path],
    output: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<Hashes> {
    let (mut sources, lens) = open(inputs, recipe.payload.clone())?;
    let layout = layout(recipe, &mut sources, &lens, &mut |_| {})?;
    let (total, len) = (lens.iter().sum::<u64>() as u128, layout.len() as u128);
    let (mut written, mut reported) = (0u128, 0u64);
    let hashes = layout::write(
        &layout,
        &mut sources,
        output,
        &|hashes| check_output(recipe, hashes),
        &mut |bytes| {
            written += bytes as u128;
            let now = (written * total / len.max(1)) as u64;
            progress(now - reported);
            reported = now;
        },
    )?;
    // an empty output reports nothing as it writes
    progress(total as u64 - reported);
    Ok(hashes)
}

#[cfg(test)]
mod tests;
