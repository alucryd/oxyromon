//! `ciars`: Nintendo 3DS CIA unpacking, from the command line.

mod ui;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Arg, ArgMatches, Command, value_parser};

fn cli() -> Command {
    Command::new("ciars")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Nintendo 3DS CIA unpacking and packing: certificates, ticket, title metadata and contents")
        .after_help(format!(
            "A CIA unpacks to a set of files, so each one gets a folder named after it.\nContents are copied out undecrypted, the way ctrtool's --plain mode leaves them.\nA folder packs into a CIA named after it, as the CDN serves a title: its tmd\nand cetk, or their newest tmd.<version> and cetk.<version>, and its contents\nnamed by their ID.\n\n{}",
            ui::AFTER_HELP
        ))
        .arg(
            Arg::new("INPUTS")
                .help("CIAs to unpack, or CDN folders to pack")
                .required(true)
                .num_args(1..)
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
    ui::run(cli(), convert)
}

/// Unpack one CIA into `<output>/<CIA stem>/`, or pack a CDN folder into
/// `<output>/<folder name>.cia`.
fn convert(
    input: &Path,
    matches: &ArgMatches,
    outputs: &mut ui::Outputs,
) -> Result<String, String> {
    if input.is_dir() {
        return pack(input, matches, outputs);
    }
    if ui::extension(input) != "cia" {
        return Err("not a CIA".into());
    }
    let size = std::fs::metadata(input).map_err(|e| e.to_string())?.len();
    let dir = ui::output_dir(input, matches)?;
    let set = outputs.claim(dir.join(input.file_stem().unwrap_or_default()))?;
    std::fs::create_dir_all(&set).map_err(|e| format!("{}: {e}", set.display()))?;

    let bar = ui::progress_bar(size, "Unpacking", input);
    let result = cia_rs::unpack(input, &set, &cia_rs::UnpackOptions::default(), &mut |n| {
        bar.inc(n)
    });
    bar.finish_and_clear();
    let written = result.map_err(|e| e.to_string())?;
    let contents = written
        .iter()
        .filter(|file| matches!(file.part, cia_rs::Part::Content(_)))
        .count();
    Ok(format!("{} ({} contents)", ui::wrote(&set), contents))
}

fn pack(input: &Path, matches: &ArgMatches, outputs: &mut ui::Outputs) -> Result<String, String> {
    let title = cia_rs::Title::from_cdn_folder(input).map_err(|e| e.to_string())?;
    let Some(cia_rs::Ticket::File(ticket)) = &title.ticket else {
        return Err("no ticket".into());
    };
    let mut size = std::fs::metadata(&title.tmd)
        .map_err(|e| e.to_string())?
        .len()
        + std::fs::metadata(ticket).map_err(|e| e.to_string())?.len();
    for path in title.contents.values() {
        size += std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    }
    let dir = ui::output_dir(input, matches)?;
    let name = input.file_name().unwrap_or_default().to_string_lossy();
    let output = outputs.claim(dir.join(format!("{name}.cia")))?;

    // optional contents left out make the bar stop short
    let bar = ui::progress_bar(size, "Packing", input);
    let result = cia_rs::pack(&title, &output, &mut |n| bar.inc(n));
    bar.finish_and_clear();
    result.map_err(|e| e.to_string())?;
    Ok(ui::wrote(&output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_is_well_formed() {
        cli().debug_assert();
    }

    #[test]
    fn takes_several_inputs_without_an_output_directory() {
        let matches = cli()
            .try_get_matches_from(["ciars", "a.cia", "b.cia"])
            .unwrap();
        assert_eq!(matches.get_many::<PathBuf>("INPUTS").unwrap().count(), 2);
        assert!(matches.get_one::<PathBuf>("output").is_none());
    }
}
