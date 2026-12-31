//! `alloyrs`: compile alloy recipes from the command line.

mod ui;

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use sha1::{Digest, Sha1};

fn cli() -> Command {
    Command::new("alloyrs")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Alloy compilation: each recipe is built from the sources it names")
        .after_help(format!(
            "Each recipe's inputs are found among the sources by their SHA-1, and its \
             files in the folder named as it, beside it. Each output is named after its \
             recipe, and its hashes printed, to be written in the recipe's [output].\n\n{}",
            ui::AFTER_HELP
        ))
        .arg(
            Arg::new("INPUTS")
                .help("TOML recipes to compile or BPS, IPS and xdelta3 patches to convert to .flux")
                .required(true)
                .num_args(1..)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("source")
                .short('s')
                .long("source")
                .help("One source file for a patch, or repeat for each recipe input")
                .required(true)
                .action(ArgAction::Append)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("keys")
                .long("keys")
                .value_parser(value_parser!(PathBuf))
                .help(
                    "Wii or Wii U keys from a keys.txt, keys.bin or otp.bin, or a Switch prod.keys",
                ),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .help("Output directory [default: next to each input]")
                .value_parser(value_parser!(PathBuf)),
        )
}

fn main() -> ExitCode {
    let mut known = HashMap::new();
    ui::run(cli(), |recipe, matches, outputs| {
        compile(recipe, matches, outputs, &mut known)
    })
}

fn sha1(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let bar = ui::progress_bar(len, "Hashing", path);
    let (mut reader, mut hasher, mut buf) = (BufReader::new(file), Sha1::new(), vec![0; 1 << 20]);
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        bar.inc(n as u64);
    }
    bar.finish_and_clear();
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The source that `output`, or its `.part`, would write over: an existing
/// file that is one of `sources`, however either is named.
fn lands_on_source<'a>(output: &Path, sources: &[&'a PathBuf]) -> Option<&'a PathBuf> {
    [output.to_path_buf(), alloy::layout::part_path(output)]
        .iter()
        .filter_map(|target| target.canonicalize().ok())
        .find_map(|target| {
            sources
                .iter()
                .find(|source| source.canonicalize().ok().as_ref() == Some(&target))
                .copied()
        })
}

/// By platform: the image builder, too, makes a disc for a disc platform.
fn output_extension<'a>(recipe: &'a alloy::Recipe, input: &Path) -> &'a str {
    match recipe.platform.as_str() {
        "gamecube" | "wii" | "ps2" | "psp" => "iso",
        "switch" => match ui::extension(input).as_str() {
            "xci" => "xci",
            _ => "nsp",
        },
        "wiiu" => match ui::extension(input).as_str() {
            "wud" => "wud",
            _ => "iso",
        },
        "vita" => match ui::extension(input).as_str() {
            "img" => "img",
            "vci" => "vci",
            _ => "psv",
        },
        platform => platform,
    }
}

fn compile(
    path: &Path,
    matches: &ArgMatches,
    outputs: &mut ui::Outputs,
    known: &mut HashMap<PathBuf, String>,
) -> Result<String, String> {
    if matches!(
        ui::extension(path).as_str(),
        "ips" | "bps" | "xdelta" | "xdelta3" | "vcdiff"
    ) {
        let sources: Vec<_> = matches.get_many::<PathBuf>("source").unwrap().collect();
        let [source] = sources.as_slice() else {
            return Err("patch conversion needs exactly one source".into());
        };
        let dir = ui::output_dir(path, matches)?;
        let output = outputs.claim(ui::output_path(&dir, path, alloy::delta::EXTENSION))?;
        if lands_on_source(&output, &sources).is_some() {
            return Err("would overwrite the source".into());
        }
        let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
        let bar = ui::progress_bar(
            path.metadata().map_err(|e| e.to_string())?.len(),
            "Converting",
            path,
        );
        let result =
            alloy::convert::convert(source, path, &output, scratch.path(), &mut |n| bar.inc(n));
        bar.finish_and_clear();
        result.map_err(|e| e.to_string())?;
        return Ok(ui::wrote(&output));
    }
    let recipe = alloy::Recipe::open(path).map_err(|e| e.to_string())?;
    let builder = alloy::builder(&recipe).map_err(|e| e.to_string())?;

    // each input among the sources, by its SHA-1, each source hashed once
    let mut inputs = Vec::new();
    for input in &recipe.inputs {
        let mut found = None;
        for source in matches.get_many::<PathBuf>("source").unwrap() {
            if !known.contains_key(source) {
                known.insert(source.clone(), sha1(source)?);
            }
            if known[source].eq_ignore_ascii_case(&input.sha1) {
                found = Some(source.clone());
                break;
            }
        }
        let name = input.name.as_deref().unwrap_or(&input.sha1);
        inputs.push(found.ok_or_else(|| format!("no source is \"{name}\""))?);
    }

    let dir = ui::output_dir(path, matches)?;
    let output = outputs.claim(ui::output_path(
        &dir,
        path,
        output_extension(&recipe, &inputs[0]),
    ))?;
    let sources: Vec<&PathBuf> = matches
        .get_many::<PathBuf>("source")
        .unwrap()
        .chain(matches.get_one::<PathBuf>("keys"))
        .collect();
    if let Some(source) = lands_on_source(&output, &sources) {
        return Err(format!(
            "would overwrite \"{}\", one of the sources",
            source.display()
        ));
    }
    let mut lens = Vec::new();
    let mut sources = alloy::Sources {
        inputs: Vec::new(),
        payload: recipe.payload.clone(),
    };
    for input in &inputs {
        let file = File::open(input).map_err(|e| format!("{}: {e}", input.display()))?;
        lens.push(file.metadata().map_err(|e| e.to_string())?.len());
        sources.inputs.push(Box::new(BufReader::new(file)));
    }

    let bar = ui::progress_bar(lens[0], "Building", path);
    let keys = matches.get_one::<PathBuf>("keys");
    let switch_keys = keys
        .filter(|_| builder.name == "hac")
        .map(|path| alloy::hac::load_keys(path, None))
        .transpose()
        .map_err(|e| e.to_string())?;
    let keys = keys
        .filter(|_| builder.name != "hac")
        .map(|path| match builder.name.as_str() {
            "wup" => alloy::wup::load_keys(path),
            _ => alloy::wii::load_keys(path),
        })
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let layout = alloy::layout_with_options(
        &recipe,
        &mut sources,
        &lens,
        &mut |n| bar.inc(n),
        alloy::Options {
            wii_keys: &keys,
            wiiu_keys: &keys,
            switch_keys: switch_keys.as_ref(),
            ..Default::default()
        },
    );
    bar.finish_and_clear();
    let layout = layout.map_err(|e| e.to_string())?;
    let bar = ui::progress_bar(layout.len(), "Writing", path);
    let hashes = alloy::layout::write(
        &layout,
        &mut sources,
        &output,
        &|hashes| alloy::check_output(&recipe, hashes),
        &mut |n| bar.inc(n),
    );
    bar.finish_and_clear();
    let hashes = hashes.map_err(|e| e.to_string())?;
    Ok(format!(
        "{} (builder {} {}, size {}, crc32 {}, sha1 {})",
        ui::wrote(&output),
        builder.name,
        builder.version,
        hashes.size,
        hashes.crc32,
        hashes.sha1
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_is_well_formed() {
        cli().debug_assert();
    }

    #[test]
    fn an_output_never_lands_on_a_source() {
        let dir = tempfile::tempdir().unwrap();
        let card = dir.path().join("Game.3ds");
        std::fs::write(&card, b"card").unwrap();
        let other = dir.path().join("Other.3ds");
        std::fs::write(&other, b"other").unwrap();
        let (card_s, other_s) = (card.clone(), other.clone());
        let sources = [&other_s, &card_s];
        // the same file by another name
        let output = dir.path().join("sub/../Game.3ds");
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        assert_eq!(lands_on_source(&output, &sources), Some(&card_s));
        // a source named as an output's part
        let part = dir.path().join("New.3ds.part");
        std::fs::write(&part, b"part").unwrap();
        assert_eq!(
            lands_on_source(&dir.path().join("New.3ds"), &[&part]),
            Some(&part)
        );
        assert_eq!(lands_on_source(&dir.path().join("New.3ds"), &sources), None);
    }

    #[test]
    fn a_pinned_image_builder_keeps_the_disc_extension() {
        let recipe = |platform| {
            alloy::Recipe::parse(
                &format!(
                    "version = 1\nname = 'Game'\nplatform = '{platform}'\n\
                     builder = {{ name = 'image', version = 1 }}\n\
                     [[inputs]]\nsha1 = '{}'\n[[ops]]\nimage = 'a.flux'\n",
                    "0".repeat(40)
                ),
                None,
            )
            .unwrap()
        };
        assert_eq!(
            output_extension(&recipe("gamecube"), "a.rvz".as_ref()),
            "iso"
        );
        assert_eq!(output_extension(&recipe("gba"), "a.gba".as_ref()), "gba");
        assert_eq!(output_extension(&recipe("vita"), "a.VCI".as_ref()), "vci");
        assert_eq!(output_extension(&recipe("wiiu"), "a.wud".as_ref()), "wud");
        assert_eq!(output_extension(&recipe("switch"), "a.xci".as_ref()), "xci");
    }

    #[test]
    fn takes_several_recipes_and_needs_sources() {
        let matches = cli()
            .try_get_matches_from([
                "alloyrs", "-s", "eu.3ds", "-s", "jp.3ds", "a.toml", "b.toml",
            ])
            .unwrap();
        assert_eq!(matches.get_many::<PathBuf>("INPUTS").unwrap().count(), 2);
        assert_eq!(matches.get_many::<PathBuf>("source").unwrap().count(), 2);
        assert!(cli().try_get_matches_from(["alloyrs", "a.toml"]).is_err());
    }
}
