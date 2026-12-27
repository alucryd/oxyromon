// SPDX-License-Identifier: GPL-3.0-or-later
//! `orers`: ORE compression and decompression, from the command line.

mod ui;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ore_rs::{Codec, Options, Profile, StoreBatch};

fn cli() -> Command {
    Command::new("orers")
        .version(env!("CARGO_PKG_VERSION"))
        .about("ORE compression and decompression: GameCube, Wii, Wii U, PlayStation 2, PlayStation 3, PSP, Xbox and Xbox 360 ISOs, Wii U WUDs, WUXs and NUS folders, 3DS CDN folders, Switch XCIs and NSPs, cartridge ROMs and CD and GD-ROM cue sheets are compressed, OREs decompressed, stores checked and repaired")
        .after_help(format!(
            "Writing an ORE from a Wii ISO needs the Wii common key among the keys, from a Wii U disc its\n\
             disc key and the Wii U common key, and the vWii common key for its vWii titles to be decrypted;\n\
             orers ships none. A Wii U NUS folder's contents are decrypted with its ticket, and kept as they\n\
             are without one; its ticket is written back beside them. A 3DS CDN folder's contents are\n\
             decrypted with its cetk and the 3DS keys, and kept as they are without. A PS3 disc is\n\
             decrypted with its disc key, as a .dkey holds it, and kept as it is without. A Switch XCI's or\n\
             NSP's NCAs are decrypted with the Switch keys and kept as they are without. Keep the ORE\n\
             private. It can hold the console-wide header key and title keys, even when thin.\n\n\
             A CD is given as its cue sheet, its tracks a file each; an SBI of the cue sheet's name beside it\n\
             is kept, and written back beside the cue sheet with the tracks.\n\n\
             A thin ORE finds its store as the nearest .ore-store up from its folder: keep the store in the\n\
             directory above every game using it. An ORE written from another ORE needs -o.\n\n{}",
            ui::AFTER_HELP
        ))
        .arg(
            Arg::new("INPUTS")
                .help("ISOs, WUXs, cue sheets, NUS and CDN folders to compress, OREs to decompress, stores to check and repair")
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
        .arg(
            Arg::new("profile")
                .short('p')
                .long("profile")
                .help("stream: 1 MiB groups, quick to read; archive: 4 MiB groups, smaller, to keep rather than play")
                .value_parser(["stream", "archive"])
                .default_value("stream"),
        )
        .arg(
            Arg::new("compression")
                .short('c')
                .long("compression")
                .help("zstd: the quicker to read; lzma2: the smaller [default: lzma2 for cartridge ROMs, zstd otherwise]")
                .value_parser(["zstd", "lzma2"]),
        )
        .arg(
            Arg::new("platform")
                .long("platform")
                .help("Cartridge the inputs are ROMs of, or floppy they are images of, taken whole, their headers not checked [default: recognised by their headers]")
                .value_parser(PossibleValuesParser::new(platforms())),
        )
        .arg(
            Arg::new("store")
                .long("store")
                .help("Store to write ISOs' chunks to, as thin OREs, and to attach OREs to; made if missing")
                .value_parser(value_parser!(PathBuf))
                .conflicts_with("detach"),
        )
        .arg(
            Arg::new("detach")
                .long("detach")
                .help("Write OREs as standalone OREs, holding their chunks themselves")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("parity")
                .long("parity")
                .help("Parity shards a store's segment gets against its 239 data shards, 0 for none: a store made with it, or one set to it, its segments sealed otherwise written again by --compact [default: 16 for a store made]")
                .value_parser(value_parser!(u8).range(0..=16)),
        )
        .arg(
            Arg::new("info")
                .short('i')
                .long("info")
                .help("Print what each ORE records about itself, how it was written and what it holds, instead of decompressing it")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("compact")
                .long("compact")
                .help("Once a store is checked, compact it, dropping what no game uses")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("recompress")
                .long("recompress")
                .help("With --compact, decode and pack every group again: the smallest store, for a read and a write of all of it")
                .requires("compact")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("keys")
                .long("keys")
                .help("Keys file: text, as Cemu's keys.txt, a BootMii keys.bin, or an otp.bin")
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("switch-keys")
                .long("switch-keys")
                .help("Switch keys: a prod.keys, and the title.keys beside it if there is one")
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("vita-keys")
                .long("vita-keys")
                .help("PS Vita keys, as name = hex lines, to store a game card's files decrypted")
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("3ds-keys")
                .long("3ds-keys")
                .help("3DS keys, as Azahar's aes_keys.txt with any seed_<title ID> lines, to store card partitions and eShop contents decrypted")
                .value_parser(value_parser!(PathBuf)),
        )
}

fn main() -> ExitCode {
    // Every input given with --store goes to it as one write, committed
    // after the last, or before a store given as an input is checked
    let mut batch = None;
    ui::run(cli(), |input, matches, outputs| {
        let result = convert(input, matches, outputs, &mut batch);
        let last = matches.get_many::<PathBuf>("INPUTS").unwrap().next_back();
        match batch.take() {
            Some(done) if last.is_some_and(|last| last == input) => commit(done, input)?,
            pending => batch = pending,
        }
        result
    })
}

/// Commit the batch, its bar named after `input`.
fn commit(batch: StoreBatch, input: &Path) -> Result<(), String> {
    let bar = ui::progress_bar(batch.unsealed(), "Committing", input);
    let committed = batch.commit(&mut |n| bar.inc(n));
    bar.finish_and_clear();
    committed
        .map(|_| ())
        .map_err(|e| format!("committing the store: {e}"))
}

/// How far a store's segment has to be no game's before a compaction copies
/// what is left of it into a new one.
const COMPACT_THRESHOLD: f64 = 0.5;

/// Decompress the ORE `input`, `size` bytes long, into `dir`.
fn decompress(
    input: &Path,
    dir: &Path,
    size: u64,
    outputs: &mut ui::Outputs,
) -> Result<String, String> {
    // A CD comes back as its cue sheet, its tracks beside it; a title
    // or a set as its folder; a ROM with the extension it had
    let reader = ore_rs::Reader::inspect(input).ok();
    if reader
        .as_ref()
        .is_some_and(|reader| reader.is_title() || reader.is_set())
    {
        let output = outputs.claim(dir.join(input.file_stem().unwrap_or_default()))?;
        let bar = ui::progress_bar(size, "Decompressing", input);
        let result = ore_rs::decompress(input, &output, &mut |n| bar.inc(n));
        bar.finish_and_clear();
        result.map_err(|e| e.to_string())?;
        return Ok(ui::wrote(&output));
    }
    let rom = reader.as_ref().and_then(|reader| reader.file_name());
    let extension = match (&reader, rom.and_then(|name| Path::new(name).extension())) {
        (Some(reader), _) if reader.is_cd() => "cue",
        (_, Some(extension)) => extension.to_str().unwrap_or("iso"),
        _ => "iso",
    };
    let output = outputs.claim(ui::output_path(dir, input, extension))?;
    let bar = ui::progress_bar(size, "Decompressing", input);
    let result = ore_rs::decompress(input, &output, &mut |n| bar.inc(n));
    bar.finish_and_clear();
    result.map_err(|e| e.to_string())?;
    Ok(ui::wrote(&output))
}

/// Write the ORE `input`, `size` bytes long, again into `dir`: attached to
/// `store`, or detached from its own without one.
fn rewrite(
    input: &Path,
    dir: &Path,
    size: u64,
    store: Option<&PathBuf>,
    options: &Options,
    outputs: &mut ui::Outputs,
    batch: &mut Option<StoreBatch>,
) -> Result<String, String> {
    let output = outputs.claim(ui::output_path(dir, input, "ore"))?;
    let bar = ui::progress_bar(size, "Rewriting", input);
    let result = match store {
        Some(store) => {
            open(batch, store, options)?.attach(input, &output, options, &mut |n| bar.inc(n))
        }
        None => ore_rs::detach(input, &output, options, &mut |n| bar.inc(n)),
    };
    bar.finish_and_clear();
    result.map_err(|e| e.to_string())?;
    Ok(ui::wrote(&output))
}

/// Load the Switch, PS Vita and 3DS keys asked for into `options`.
fn load_console_keys(matches: &ArgMatches, options: &mut Options) -> Result<(), String> {
    if let Some(path) = matches.get_one::<PathBuf>("switch-keys") {
        let failed = |e: ore_rs::Error| format!("{}: {e}", path.display());
        let mut keys = ore_rs::SwitchKeys::load(path).map_err(failed)?;
        let title_keys = path.with_file_name("title.keys");
        if title_keys.is_file() {
            keys.load_title_keys(&title_keys).map_err(failed)?;
        }
        options.switch_keys = Some(std::sync::Arc::new(keys));
    }
    if let Some(path) = matches.get_one::<PathBuf>("vita-keys") {
        let keys = ore_rs::VitaKeys::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
        options.vita_keys = Some(std::sync::Arc::new(keys));
    }
    if let Some(path) = matches.get_one::<PathBuf>("3ds-keys") {
        let keys = ore_rs::CtrKeys::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
        options.ctr_keys = Some(std::sync::Arc::new(keys));
    }
    Ok(())
}

/// Check and repair `input` if it is a store, and compact it with `--compact`; with an ORE, attach it to a store,
/// detach it, or decompress it; compress anything else.
fn convert(
    input: &Path,
    matches: &ArgMatches,
    outputs: &mut ui::Outputs,
    batch: &mut Option<StoreBatch>,
) -> Result<String, String> {
    // A question, which neither makes, checks nor changes a store
    if matches.get_flag("info") {
        return match input.is_file() && ore_rs::is_ore(input).map_err(|e| e.to_string())? {
            true => info(input),
            false => Err("not an ORE".into()),
        };
    }
    let mut options = options(matches, input);
    // A folder is a store to check, or a Wii U title or, named its
    // platform, a game's ROMs to compress, or a PSN entry
    let title = ore_rs::is_title_folder(input)
        || ore_rs::is_psn_folder(input)
        || (input.is_dir() && options.platform.is_some() && !input.join("store.index").is_file());
    if input.is_dir() && !title {
        // Checking a store takes its lock, which an open batch holds
        if let Some(open) = batch.take() {
            commit(open, input)?;
        }
        return store(input, matches, &options);
    }
    let size = match title {
        true => folder_size(input),
        false => std::fs::metadata(input).map(|m| m.len()),
    }
    .map_err(|e| e.to_string())?;
    let is_ore = ore_rs::is_ore(input).map_err(|e| e.to_string())?;
    let dir = ui::output_dir(input, matches)?;
    let store = matches.get_one::<PathBuf>("store");
    // Before the batch opens: once open, it holds the store's lock until
    // committed after the last input, which setting the parity waits on
    if let Some(store) = store
        && batch.is_none()
    {
        set_up_store(store, matches)?;
    }
    if is_ore {
        if store.is_some() || matches.get_flag("detach") {
            return rewrite(input, &dir, size, store, &options, outputs, batch);
        }
        return decompress(input, &dir, size, outputs);
    }

    let keys = match matches.get_one::<PathBuf>("keys") {
        Some(path) => ore_rs::load_keys(path).map_err(|e| format!("{}: {e}", path.display()))?,
        None => Vec::new(),
    };
    load_console_keys(matches, &mut options)?;
    // A folder's name may hold a dot, which is not an extension
    let output = match title {
        true => dir.join(format!(
            "{}.ore",
            input.file_name().unwrap_or_default().to_string_lossy()
        )),
        false => ui::output_path(&dir, input, "ore"),
    };
    let output = outputs.claim(output)?;
    let bar = ui::progress_bar(size, "Compressing", input);
    let result = match store {
        Some(store) => {
            open(batch, store, &options)?
                .compress(input, &output, &options, &keys, &mut |n| bar.inc(n))
        }
        None => ore_rs::compress(input, &output, &options, &keys, &mut |n| bar.inc(n)),
    };
    bar.finish_and_clear();
    let stats = result.map_err(|e| e.to_string())?;
    // How big the output is next to the original.
    Ok(format!(
        "{} ({:.1}%)",
        ui::wrote(&output),
        stats.ratio_percent()
    ))
}

/// What the ORE `input` records about itself, a line a fact.
fn info(input: &Path) -> Result<String, String> {
    use indicatif::HumanBytes;
    let details = ore_rs::Reader::inspect(input)
        .map_err(|e| e.to_string())?
        .details();
    let mut lines = vec![
        input.display().to_string(),
        format!("  Writer      {}", details.tool),
        format!(
            "  Holds       {} {}{}, {}",
            details.platform,
            details.media,
            details
                .file_name
                .as_ref()
                .map(|name| format!(" {name}"))
                .unwrap_or_default(),
            HumanBytes(details.size)
        ),
        format!(
            "  Stored in   {} ({:.1}%), {} records",
            HumanBytes(details.file_size),
            details.file_size as f64 * 100.0 / details.size.max(1) as f64,
            details.records
        ),
        format!(
            "  Encoding    {} profile, {} level {}, {} groups, {} chunker",
            details.profile,
            details.codec,
            details.level,
            HumanBytes(details.group_size),
            details.chunker
        ),
        format!(
            "  Store       {}",
            match &details.store {
                Some(uuid) => format!("thin, chunks in store {uuid}"),
                None => "standalone".into(),
            }
        ),
        format!(
            "  File index  {}",
            if details.file_index { "yes" } else { "no" }
        ),
    ];
    if let Some(policy) = &details.decrypt_policy {
        lines.push(format!("  Encryption  {policy}"));
    }
    if let Some(ticket) = &details.ticket {
        lines.push(format!("  Ticket      {ticket}"));
    }
    for area in &details.areas {
        let mut line = format!(
            "  Area        {} x{}, {}",
            area.kind,
            area.count,
            HumanBytes(area.bytes)
        );
        if let Some(codec) = &area.codec {
            line += &format!(", {codec}");
        }
        if let Some(key) = &area.keyreq {
            line += &format!(", needs {key}");
        }
        lines.push(line);
    }
    for step in &details.ledger {
        lines.push(format!(
            "  Step        {}{}{}",
            step.id,
            step.bytes
                .map(|bytes| format!(", {}", HumanBytes(bytes)))
                .unwrap_or_default(),
            if step.verified { ", verified" } else { "" }
        ));
    }
    for hash in &details.identity {
        lines.push(format!(
            "  {:<11} {} ({})",
            hash.algo, hash.value, hash.view
        ));
    }
    Ok(lines.join("\n"))
}

/// The bytes of the files in the folder `dir`.
fn folder_size(dir: &Path) -> std::io::Result<u64> {
    let mut size = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            size += entry.metadata()?.len();
        }
    }
    Ok(size)
}

/// The batch writing to `store`, opened by the first input to need it.
fn open<'a>(
    batch: &'a mut Option<StoreBatch>,
    store: &Path,
    options: &Options,
) -> Result<&'a mut StoreBatch, String> {
    if batch.is_none() {
        *batch = Some(
            StoreBatch::open(store, options).map_err(|e| format!("{}: {e}", store.display()))?,
        );
    }
    Ok(batch.as_mut().unwrap())
}

/// Make the store `store` if missing, with the parity asked for, or set an
/// existing one's to it.
fn set_up_store(store: &Path, matches: &ArgMatches) -> Result<(), String> {
    let parity = matches.get_one::<u8>("parity").copied();
    let result = if !store.exists() {
        let mut options = ore_rs::StoreOptions::default();
        if let Some(parity) = parity {
            options.parity = parity;
        }
        ore_rs::create_store(store, &options)
    } else if let Some(parity) = parity {
        ore_rs::set_parity(store, parity).map(|_| ())
    } else {
        Ok(())
    };
    result.map_err(|e| format!("{}: {e}", store.display()))
}

/// Check the store `input`, repairing what its parity covers, then compact
/// it if asked to and nothing is lost.
fn store(input: &Path, matches: &ArgMatches, options: &Options) -> Result<String, String> {
    if let Some(&parity) = matches.get_one::<u8>("parity") {
        ore_rs::set_parity(input, parity).map_err(|e| format!("{}: {e}", input.display()))?;
    }
    let size = ore_rs::store_size(input).map_err(|e| e.to_string())?;
    let bar = ui::progress_bar(size, "Checking", input);
    let checked = ore_rs::check_store(input, true, &mut |n| bar.inc(n));
    bar.finish_and_clear();
    let checked = checked.map_err(|e| e.to_string())?;
    if checked.lost_groups > 0 {
        let games: Vec<String> = checked
            .lost_games
            .iter()
            .map(|game| game.display().to_string())
            .collect();
        return Err(format!(
            "{} groups past repair, used by: {}",
            checked.lost_groups,
            games.join(", ")
        ));
    }
    let mut message = format!(
        "checked {}: {} segments, {} of {} damaged blocks repaired",
        input.display(),
        checked.segments,
        checked.repaired,
        checked.damaged
    );
    if matches.get_flag("compact") {
        let size = ore_rs::store_size(input).map_err(|e| e.to_string())?;
        let bar = ui::progress_bar(size, "Compacting", input);
        let compacted = ore_rs::compact(
            input,
            options,
            COMPACT_THRESHOLD,
            matches.get_flag("recompress"),
            &mut |n| bar.inc(n),
        );
        bar.finish_and_clear();
        let compacted = compacted.map_err(|e| e.to_string())?;
        message += &format!(
            "; compacted: {} games, {} to {} bytes",
            compacted.games, compacted.before, compacted.after
        );
    }
    Ok(message)
}

/// The platforms an input can be named: cartridges, then floppies.
fn platforms() -> impl Iterator<Item = &'static str> {
    ore_rs::CARTRIDGE_PLATFORMS
        .into_iter()
        .chain(ore_rs::FLOPPY_PLATFORMS)
}

fn options(matches: &ArgMatches, input: &Path) -> Options {
    let platform = matches
        .get_one::<String>("platform")
        .and_then(|name| platforms().find(|known| known == name));
    Options {
        profile: match matches.get_one::<String>("profile").unwrap().as_str() {
            "archive" => Profile::Archive,
            _ => Profile::Stream,
        },
        codec: match matches.get_one::<String>("compression").map(String::as_str) {
            Some("lzma2") => Codec::Lzma2,
            Some(_) => Codec::Zstd,
            // An input it cannot read fails on its own, as it is converted
            None => ore_rs::default_codec(input, platform).unwrap_or(Codec::Zstd),
        },
        platform,
        switch_keys: None,
        vita_keys: None,
        ctr_keys: None,
        ctr_names: None,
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
    fn takes_several_inputs_and_defaults_to_stream() {
        let matches = cli()
            .try_get_matches_from(["orers", "a.iso", "b.ore"])
            .unwrap();
        assert_eq!(matches.get_many::<PathBuf>("INPUTS").unwrap().count(), 2);
        assert_eq!(matches.get_one::<String>("profile").unwrap(), "stream");
        // The codec is each input's own unless given
        assert!(matches.get_one::<String>("compression").is_none());
    }

    #[test]
    fn a_store_and_detaching_exclude_each_other() {
        assert!(
            cli()
                .try_get_matches_from(["orers", "--store", "s", "--detach", "a.ore"])
                .is_err()
        );
    }
}
