//! `psvrs`: PlayStation Vita game card dumps, from the command line.

mod ui;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};

fn cli() -> Command {
    Command::new("psvrs")
        .version(env!("CARGO_PKG_VERSION"))
        .about("PlayStation Vita game cards: each PSV or VCI dump is written as its image alone, each image back to its dump")
        .after_help(format!(
            "An image alone takes its header back from the .hdr beside it, and what \
             followed it from the .ftr, which writing it leaves there.\n\n{}",
            ui::AFTER_HELP
        ))
        .arg(
            Arg::new("INPUTS")
                .help("PSV or VCI dumps to write as images, images to write back, or any dump to extract")
                .required(true)
                .num_args(1..)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("extract")
                .long("extract")
                .help("Extract the card's files to a folder instead")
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

/// `input` with its extension replaced by `extension`, keeping any dot in
/// the stem.
fn sidecar(input: &Path, extension: &str) -> PathBuf {
    ui::output_path(input.parent().unwrap_or(Path::new("")), input, extension)
}

fn convert(
    input: &Path,
    matches: &ArgMatches,
    outputs: &mut ui::Outputs,
) -> Result<String, String> {
    let image = psv_rs::Image::open(input).map_err(|e| e.to_string())?;
    if matches.get_flag("extract") {
        let dir = ui::output_dir(input, matches)?;
        let stem = input.file_stem().unwrap_or_default();
        let output = outputs.claim(dir.join(stem))?;
        let bar = ui::progress_bar(image.size, "Extracting", input);
        let result = psv_rs::extract(input, &output, &mut |n| bar.inc(n));
        bar.finish_and_clear();
        let files = result.map_err(|e| e.to_string())?;
        return Ok(format!("{} ({} files)", ui::wrote(&output), files.len()));
    }
    match image.kind {
        psv_rs::Kind::Psv | psv_rs::Kind::Vci => {
            let dir = ui::output_dir(input, matches)?;
            let output = outputs.claim(ui::output_path(&dir, input, "img"))?;
            let hdr = outputs.claim(ui::output_path(&dir, input, "hdr"))?;
            let ftr = outputs.claim(ui::output_path(&dir, input, "ftr"))?;
            let bar = ui::progress_bar(image.size, "Writing", input);
            let result = psv_rs::to_img(input, &output, &mut |n| bar.inc(n));
            bar.finish_and_clear();
            let stripped = result.map_err(|e| e.to_string())?;
            std::fs::write(&hdr, stripped.header).map_err(|e| format!("{}: {e}", hdr.display()))?;
            if !stripped.footer.is_empty() {
                std::fs::write(&ftr, &stripped.footer)
                    .map_err(|e| format!("{}: {e}", ftr.display()))?;
            } else if ftr.is_file() {
                // an earlier dump's footer would go back on this one
                std::fs::remove_file(&ftr).map_err(|e| format!("{}: {e}", ftr.display()))?;
            }
            Ok(ui::wrote(&output))
        }
        psv_rs::Kind::Img => {
            let hdr = sidecar(input, "hdr");
            let header = std::fs::read(&hdr).map_err(|e| format!("{}: {e}", hdr.display()))?;
            let header: [u8; psv_rs::HEADER] = header
                .try_into()
                .map_err(|_| format!("{} is not {} bytes", hdr.display(), psv_rs::HEADER))?;
            let ftr = sidecar(input, "ftr");
            let footer = if ftr.is_file() {
                std::fs::read(&ftr).map_err(|e| format!("{}: {e}", ftr.display()))?
            } else {
                vec![]
            };
            let extension = if &header[..4] == psv_rs::VCI_MAGIC {
                "vci"
            } else {
                "psv"
            };
            let dir = ui::output_dir(input, matches)?;
            let output = outputs.claim(ui::output_path(&dir, input, extension))?;
            let bar = ui::progress_bar(image.size, "Writing", input);
            let result = psv_rs::from_img(
                input,
                &psv_rs::Stripped { header, footer },
                &output,
                &mut |n| bar.inc(n),
            );
            bar.finish_and_clear();
            result.map_err(|e| e.to_string())?;
            Ok(ui::wrote(&output))
        }
        psv_rs::Kind::BlackFin => {
            Err("a BlackFin dump has no PSV or VCI header to take off: --extract its files".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_is_well_formed() {
        cli().debug_assert();
    }

    #[test]
    fn sidecars_keep_the_dots_of_the_stem() {
        assert_eq!(
            sidecar(Path::new("dir/Game Vol.2.img"), "hdr"),
            Path::new("dir/Game Vol.2.hdr")
        );
    }
}
