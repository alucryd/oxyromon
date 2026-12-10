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
    let output = outputs.claim(dir.join(input.file_stem().unwrap_or_default()))?;
    let total = packages.iter().map(|package| package.stored_size).sum();
    let bar = ui::progress_bar(total, "Extracting", input);
    let result = (0..packages.len()).try_for_each(|index| {
        nup.extract(
            index,
            &output.join(package_dir(packages, index)),
            &mut |n| bar.inc(n),
        )
    });
    bar.finish_and_clear();
    result.map_err(|e| e.to_string())?;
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
