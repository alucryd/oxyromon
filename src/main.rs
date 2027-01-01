// the As*/To* romfile conversion traits intentionally take `self` by value to
// wrap it, mirroring the documented As*(parse)/To*(convert) naming convention
#![allow(clippy::wrong_self_convention)]
// stdout carries JSON-RPC under `oxyromon mcp`
#![deny(clippy::print_stdout)]

mod alloy;
mod archive;
mod benchmark;
mod chd;
mod check_roms;
mod cia;
mod common;
mod compact_roms;
mod config;
mod convert_roms;
mod crc32;
mod create_dats;
mod database;
mod download_dats;
mod export_roms;
mod gdi;
mod generate_playlists;
mod identify;
mod import_clone_lists;
mod import_dats;
mod import_irds;
mod import_keys;
mod import_metadata;
mod import_patches;
mod import_roms;
mod info;
mod iso;
#[cfg(feature = "mcp")]
mod mcp;
mod mimetype;
mod model;
#[cfg(feature = "server")]
mod mutation;
mod nsz;
mod nup;
mod ore;
mod progress;
mod prompt;
mod ps3;
mod psv;
mod purge_games;
mod purge_irds;
mod purge_roms;
mod purge_systems;
#[cfg(feature = "server")]
mod query;
mod rebuild_roms;
mod report;
mod rvz;
#[cfg(feature = "server")]
mod server;
mod sort_roms;
#[cfg(test)]
mod test_support;
mod transcode;
mod util;
#[cfg(feature = "server")]
mod validator;
mod wbfs;
mod wux;
mod xdelta;
mod xps;
mod xso;

use anyhow::{Context, Result};
use clap::{ArgMatches, Command};
use config::{get_rom_directory, get_tmp_directory};
use database::*;
use dotenvy::dotenv;
use env_logger::Builder;
use indicatif_log_bridge::LogWrapper;
use progress::*;
use std::env;
use util::*;

/// The command-line interface, every subcommand the features built in.
fn cli() -> Command {
    #[cfg_attr(not(feature = "server"), allow(unused_mut))]
    let mut subcommands = vec![
        info::subcommand(),
        identify::subcommand(),
        config::subcommand(),
        create_dats::subcommand(),
        import_dats::subcommand(),
        download_dats::subcommand(),
        import_irds::subcommand(),
        import_patches::subcommand(),
        import_keys::subcommand(),
        import_clone_lists::subcommand(),
        import_metadata::subcommand(),
        import_roms::subcommand(),
        purge_games::subcommand(),
        purge_irds::subcommand(),
        sort_roms::subcommand(),
        convert_roms::subcommand(),
        export_roms::subcommand(),
        rebuild_roms::subcommand(),
        check_roms::subcommand(),
        purge_roms::subcommand(),
        compact_roms::subcommand(),
        purge_systems::subcommand(),
        generate_playlists::subcommand(),
        benchmark::subcommand(),
    ];
    #[cfg(feature = "mcp")]
    subcommands.push(mcp::subcommand());
    #[cfg(feature = "server")]
    subcommands.push(server::subcommand());
    let help = help_by_task(&subcommands);
    Command::new(env!("CARGO_BIN_NAME"))
        .version(env!("CARGO_PKG_VERSION"))
        .about(env!("CARGO_PKG_DESCRIPTION"))
        .author(env!("CARGO_PKG_AUTHORS"))
        .subcommands(subcommands)
        .help_template(help)
}

/// Every command under what it is for, as `docs/src/commands/index.md` has
/// them. A task none of whose commands are built in is left out.
const TASKS: &[(&str, &[&str])] = &[
    (
        "Set oxyROMon up",
        &["config", "import-keys", "benchmark", "info"],
    ),
    (
        "Say which games exist",
        &["import-dats", "download-dats", "create-dats", "import-irds"],
    ),
    (
        "Refine the 1G1R election",
        &["import-clone-lists", "import-metadata"],
    ),
    ("Add files", &["import-roms", "import-patches"]),
    (
        "Organize them",
        &["sort-roms", "generate-playlists", "rebuild-roms"],
    ),
    ("Change or copy them", &["convert-roms", "export-roms"]),
    (
        "Look after them",
        &["identify", "check-roms", "compact-roms"],
    ),
    (
        "Remove things",
        &["purge-roms", "purge-games", "purge-irds", "purge-systems"],
    ),
    ("Use it from somewhere else", &["server", "mcp"]),
];

/// The template of `--help`: clap has no headings for commands.
fn help_by_task(subcommands: &[Command]) -> String {
    let mut help = String::from("{about-with-newline}\n{usage-heading} {usage}\n");
    for (task, names) in TASKS {
        let mut commands = names
            .iter()
            .filter_map(|name| {
                subcommands
                    .iter()
                    .find(|command| command.get_name() == *name)
            })
            .peekable();
        if commands.peek().is_none() {
            continue;
        }
        help.push_str(&format!("\n{task}:\n"));
        for command in commands {
            let about = command.get_about().map(ToString::to_string);
            help.push_str(&format!(
                "  {:<18}  {}\n",
                command.get_name(),
                about.unwrap_or_default()
            ));
        }
    }
    help.push_str(
        "\nOptions:\n{options}\n\n\
         Run `oxyromon` alone to see where to start, and `oxyromon help <COMMAND>` for a command.\n",
    );
    help
}

/// The help of `--system` where it selects by name.
const SYSTEM_HELP: &str = "Select systems by their whole name, in any case; % stands for any part of it, as in \"%Game Boy%\"";

#[tokio::main]
async fn main() -> Result<()> {
    let matches = cli().get_matches();

    // alone, it says where to start
    let nothing = ArgMatches::default();
    let (subcommand, sub_matches) = matches.subcommand().unwrap_or(("", &nothing));
    dotenv().ok();

    let logger = Builder::from_env("OXYROMON_LOG_LEVEL").build();
    let level = logger.filter();
    let multi = get_multi_progress().clone();
    LogWrapper::new(multi, logger).try_init().unwrap();
    log::set_max_level(level);

    // indicatif hides the bars when stderr is not a terminal, and with them
    // every line printed above them: the commands print those to stderr
    // themselves then. `mcp` and `server` report to their clients, as before.
    set_plain_output(get_multi_progress().is_hidden() && !matches!(subcommand, "mcp" | "server"));

    let progress_bar = get_progress_bar(0, get_none_progress_style());

    print_separator(&progress_bar);
    print_header(
        &progress_bar,
        &format!("oxyROMon {}", env!("CARGO_PKG_VERSION")),
    );
    print_separator(&progress_bar);

    let data_directory = config::get_data_directory()?;
    create_directory(&progress_bar, &data_directory, true).await?;

    let db_file = data_directory.join("oxyromon.db");
    if !db_file.is_file() {
        create_file(&progress_bar, &db_file, true).await?;
    }
    // the database stores text: its path must be valid UTF-8
    let db_file = db_file
        .to_str()
        .with_context(|| format!("Database path \"{}\" is not valid UTF-8", db_file.display()))?;
    let pool = establish_connection(db_file).await;

    // make sure rom and tmp directories are initialized
    get_rom_directory(&mut pool.acquire().await.unwrap()).await;
    get_tmp_directory(&mut pool.acquire().await.unwrap()).await;

    // the CLI pool only has a single connection, scope it so it is released
    // before optimize_database acquires one
    {
        let connection = &mut pool.acquire().await.unwrap();
        match subcommand {
            "" => info::get_started(connection, &progress_bar).await?,
            "info" => info::main(connection, &progress_bar).await?,
            "identify" => identify::main(connection, sub_matches, &progress_bar).await?,
            "config" => config::main(connection, sub_matches, &progress_bar).await?,
            "create-dats" => create_dats::main(connection, sub_matches, &progress_bar).await?,
            "import-dats" => import_dats::main(connection, sub_matches, &progress_bar).await?,
            "download-dats" => download_dats::main(connection, sub_matches, &progress_bar).await?,
            "import-irds" => import_irds::main(connection, sub_matches, &progress_bar).await?,
            "purge-games" => purge_games::main(connection, sub_matches, &progress_bar).await?,
            "purge-irds" => purge_irds::main(connection, sub_matches, &progress_bar).await?,
            "import-patches" => {
                import_patches::main(connection, sub_matches, &progress_bar).await?
            }
            "import-keys" => import_keys::main(connection, sub_matches, &progress_bar).await?,
            "import-clone-lists" => {
                import_clone_lists::main(connection, sub_matches, &progress_bar).await?
            }
            "import-metadata" => {
                import_metadata::main(connection, sub_matches, &progress_bar).await?
            }
            "import-roms" => import_roms::main(connection, sub_matches, &progress_bar).await?,
            "sort-roms" => sort_roms::main(connection, sub_matches, &progress_bar).await?,
            "convert-roms" => convert_roms::main(connection, sub_matches, &progress_bar).await?,
            "export-roms" => export_roms::main(connection, sub_matches, &progress_bar).await?,
            "rebuild-roms" => rebuild_roms::main(connection, sub_matches, &progress_bar).await?,
            "check-roms" => check_roms::main(connection, sub_matches, &progress_bar).await?,
            "purge-roms" => purge_roms::main(connection, sub_matches, &progress_bar).await?,
            "compact-roms" => compact_roms::main(connection, sub_matches, &progress_bar).await?,
            "purge-systems" => purge_systems::main(connection, sub_matches, &progress_bar).await?,
            "generate-playlists" => {
                generate_playlists::main(connection, sub_matches, &progress_bar).await?
            }
            "benchmark" => benchmark::main(connection, sub_matches, &progress_bar).await?,
            _ => (),
        }
    }
    // long-lived servers run outside the single-connection scope above and
    // keep serving on the pool
    #[cfg(feature = "mcp")]
    if subcommand == "mcp" {
        mcp::main(pool.clone(), sub_matches).await?;
    }
    #[cfg(feature = "server")]
    if subcommand == "server" {
        server::main(pool.clone(), sub_matches).await?;
    }
    optimize_database(pool).await;
    Ok(())
}

#[cfg(test)]
mod tests;
