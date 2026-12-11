//! `nuprs`: NUP containers, from the command line.

mod ui;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use nup_rs::{Kind, Nup, Package};

fn cli() -> Command {
    Command::new("nuprs")
        .version(env!("CARGO_PKG_VERSION"))
        .about("NUP containers: each is extracted to a folder named after it, or verified")
        .after_help(format!(
            "Packages are extracted as the reference packer reads them: base/, \
             updates/<version>/ and dlc/<title ID>/<index>/.\n\n{}",
            ui::AFTER_HELP
        ))
        .arg(
            Arg::new("INPUTS")
                .help("NUP containers")
                .required(true)
                .num_args(1..)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("verify")
                .long("verify")
                .help("Check every file against its SHA-256 instead, writing nothing")
                .action(ArgAction::SetTrue),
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
    ui::run(cli(), convert)
}

/// Where the package at `index` goes in its container's folder, as the
/// reference packer lays out what it packs.
fn package_dir(packages: &[Package], index: usize) -> PathBuf {
    let package = &packages[index];
    match package.kind {
        Kind::Base => PathBuf::from("base"),
        Kind::Update => Path::new("updates").join(package.version.to_string()),
        Kind::Addon => {
            let nth = packages[..index]
                .iter()
                .filter(|other| other.kind == Kind::Addon && other.title_id == package.title_id)
                .count();
            Path::new("dlc")
                .join(format!("{:016x}", package.title_id))
                .join(nth.to_string())
        }
        kind => Path::new(kind.name())
            .join(format!("{:016x}", package.title_id))
            .join(package.version.to_string()),
    }
}

/// `<output>.part`.
fn part(output: &Path) -> PathBuf {
    let mut part = output.as_os_str().to_owned();
    part.push(".part");
    PathBuf::from(part)
}

fn convert(
    input: &Path,
    matches: &ArgMatches,
    outputs: &mut ui::Outputs,
) -> Result<String, String> {
    let nup = Nup::open(input).map_err(|e| e.to_string())?;
    let packages = nup.packages();
    if matches.get_flag("verify") {
        let bar = ui::progress_bar(nup.size(), "Verifying", input);
        let result = nup.verify(&mut |n| bar.inc(n));
        bar.finish_and_clear();
        result.map_err(|e| e.to_string())?;
        return Ok(format!(
            "Verified \"{}\" ({} packages)",
            input.display(),
            packages.len()
        ));
    }
    let dir = ui::output_dir(input, matches)?;
    let stem = input.file_stem().unwrap_or_default();
    let output = outputs.claim(dir.join(stem))?;
    // the staging folder is written and deleted too: an earlier input's
    // output may be named like it
    outputs.claim(part(&output))?;
    // replacing the folder would delete an input inside it; paths resolved,
    // `..` and symlinks included, the folder's by its existing parent
    // a bare file name's parent is empty, the current directory
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        &dir
    };
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (folder, part) = (dir.join(stem), part(&dir.join(stem)));
    // an input that doesn't resolve isn't there to delete, and fails on its own
    let others = matches.get_many::<PathBuf>("INPUTS").unwrap();
    for other in others.filter_map(|other| std::fs::canonicalize(other).ok()) {
        if other.starts_with(&folder) || other.starts_with(&part) {
            return Err(format!(
                "would replace \"{}\", which holds \"{}\", one of the inputs",
                output.display(),
                other.display()
            ));
        }
    }
    // every package staged in <output>.part, so a failure leaves nothing
    // behind and an earlier extraction whole
    if part.exists() {
        std::fs::remove_dir_all(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    }
    let total = packages.iter().map(|package| package.stored_size).sum();
    let bar = ui::progress_bar(total, "Extracting", input);
    let result = (0..packages.len())
        .try_for_each(|index| {
            nup.extract(index, &part.join(package_dir(packages, index)), &mut |n| {
                bar.inc(n)
            })
        })
        .map_err(|e| e.to_string())
        .and_then(|()| {
            if folder.exists() {
                std::fs::remove_dir_all(&folder)
                    .map_err(|e| format!("{}: {e}", folder.display()))?;
            }
            std::fs::rename(&part, &folder).map_err(|e| format!("{}: {e}", folder.display()))
        });
    bar.finish_and_clear();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    result?;
    let files: u64 = packages.iter().map(|package| package.files).sum();
    Ok(format!(
        "{} ({} packages, {files} files)",
        ui::wrote(&output),
        packages.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_is_well_formed() {
        cli().debug_assert();
    }
}
