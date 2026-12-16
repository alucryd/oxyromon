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
                .help("Recipes to compile, TOML")
                .required(true)
                .num_args(1..)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("source")
                .short('s')
                .long("source")
                .help("A game the recipes are made from, decrypted; repeat for each")
                .required(true)
                .action(ArgAction::Append)
                .value_parser(value_parser!(PathBuf)),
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

fn compile(
    path: &Path,
    matches: &ArgMatches,
    outputs: &mut ui::Outputs,
    known: &mut HashMap<PathBuf, String>,
) -> Result<String, String> {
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
    // shortcut: the platform names the extension, true of 3ds alone; map it when a second builder comes
    let output = outputs.claim(ui::output_path(&dir, path, &recipe.platform))?;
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
    let layout = alloy::layout(&recipe, &mut sources, &lens, &mut |n| bar.inc(n));
    bar.finish_and_clear();
    let layout = layout.map_err(|e| e.to_string())?;
    let bar = ui::progress_bar(layout.len(), "Writing", path);
    let hashes = alloy::layout::write(&layout, &mut sources, &output, &mut |n| bar.inc(n));
    bar.finish_and_clear();
    let hashes = hashes.map_err(|e| e.to_string())?;
    alloy::check_output(&recipe, &hashes).map_err(|e| e.to_string())?;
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
