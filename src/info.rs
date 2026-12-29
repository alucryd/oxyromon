use super::archive;
use super::chd;
use super::cia;
use super::config::get_rom_directory;
use super::database::*;
use super::model::LibraryStats;
use super::nsz;
use super::nup;
use super::ore;
use super::progress::*;
use super::psv;
use super::rvz;
use super::util::get_system_directory;
use super::wbfs;
use super::wux;
use super::xdelta;
use super::xps;
use super::xso;
use anyhow::Result;
use clap::Command;
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::path::Path;

pub fn subcommand() -> Command {
    Command::new("info")
        .about("Print what the library holds, its systems and the format libraries' versions")
}

/// The libraries each format comes from, by name, with their versions; shared
/// by `info`, GraphQL and MCP.
pub async fn dependencies() -> Vec<(&'static str, Result<String>)> {
    let mut deps = vec![
        ("sevenz-rust2", archive::get_version().await),
        ("chd-rs", chd::get_version().await),
        ("cia-rs", cia::get_version().await),
        ("xps-rs", xps::get_version().await),
        ("xso-rs", xso::get_version().await),
        ("nsz-rs", nsz::get_version().await),
        ("nup-rs", nup::get_version().await),
        ("xdelta-rs", xdelta::get_version().await),
        ("wux-rs", wux::get_version().await),
        ("ore-rs", ore::get_version().await),
        ("rvz-rs", rvz::get_version().await),
        ("wbfs-rs", wbfs::get_version().await),
        ("psv-rs", psv::get_version().await),
    ];
    deps.sort_by_key(|(name, _)| *name);
    deps
}

pub async fn main(connection: &mut SqliteConnection, progress_bar: &ProgressBar) -> Result<()> {
    start_action(progress_bar, None);

    print_header(progress_bar, "Library");
    let rom_directory = get_rom_directory(connection).await;
    let library = count_library(connection).await;
    print_library(progress_bar, &rom_directory, &library);
    print_separator(progress_bar);

    print_header(progress_bar, "Systems");
    let systems = find_systems(connection).await;
    if systems.is_empty() {
        print_info(progress_bar, "None yet: import a DAT first");
    }
    for system in systems {
        print_info(
            progress_bar,
            &format!(
                "{}: {} of {} games complete",
                system.name, system.games_complete, system.games_total
            ),
        );
        let directory = get_system_directory(connection, &system).await?;
        print_line(progress_bar, format!("      {}", directory.display()));
    }
    print_separator(progress_bar);

    // Dependencies
    print_header(progress_bar, "Dependencies");

    for (name, result) in &dependencies().await {
        match result {
            Ok(version) => print_success(progress_bar, &format!("{}: {}", name, version)),
            Err(_) => print_skip(progress_bar, &format!("{}: not found", name)),
        }
    }

    print_separator(progress_bar);

    print_line(
        progress_bar,
        "  If you find oxyromon useful, please consider buying me a coffee:",
    );
    print_line(progress_bar, "  https://ko-fi.com/alucryd");

    progress_bar.finish_and_clear();

    Ok(())
}

/// What is owned, against what the DATs list.
fn print_library(progress_bar: &ProgressBar, rom_directory: &Path, library: &LibraryStats) {
    print_info(
        progress_bar,
        &format!("Directory: {}", rom_directory.display()),
    );
    print_info(
        progress_bar,
        &format!(
            "Owned:     {} complete and {} incomplete games, in {} files",
            library.games_complete, library.games_incomplete, library.romfiles
        ),
    );
    print_info(
        progress_bar,
        &format!(
            "Catalog:   {} games and {} ROMs, in {} systems",
            library.games, library.roms, library.systems
        ),
    );
}

/// What `oxyromon` alone prints: where the library is, and what to do next.
pub async fn get_started(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let rom_directory = get_rom_directory(connection).await;
    let library = count_library(connection).await;
    let steps: &[(&str, &str)] = if library.systems == 0 {
        print_header(progress_bar, "Get started");
        print_info(
            progress_bar,
            &format!("Your library will be in {}", rom_directory.display()),
        );
        &[
            (
                "Keep it elsewhere",
                "oxyromon config --set ROM_DIRECTORY /path/to/library",
            ),
            (
                "Import a DAT, the list of a system's games",
                "oxyromon import-dats \"Nintendo - Game Boy.dat\"",
            ),
            (
                "Import your ROM files, which moves those it matches there",
                "oxyromon import-roms /path/to/roms",
            ),
        ]
    } else {
        print_header(progress_bar, "Your library");
        print_library(progress_bar, &rom_directory, &library);
        &[
            (
                "Import ROM files, which moves those it matches there",
                "oxyromon import-roms /path/to/roms",
            ),
            ("See your systems and their directories", "oxyromon info"),
        ]
    };
    print_separator(progress_bar);
    for (goal, command) in steps
        .iter()
        .chain(&[("See every command", "oxyromon --help")])
    {
        print_line(progress_bar, format!("  {goal}:"));
        print_line(progress_bar, format!("    {command}"));
    }
    progress_bar.finish_and_clear();
    Ok(())
}

#[cfg(test)]
mod tests;
