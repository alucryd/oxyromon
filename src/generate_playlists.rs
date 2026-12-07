use super::common::*;
use super::database::*;
use super::download_dats::REDUMP_SYSTEM_URL;
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::prompt::*;
use super::util::*;
use anyhow::{Context, Result};
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use regex::Regex;
use sqlx::sqlite::SqliteConnection;
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::io::BufWriter;

pub static DISC_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" \(Disc \d+\).*").unwrap());

pub fn subcommand() -> Command {
    Command::new("generate-playlists")
        .about("Generate M3U playlists for multi-disc games")
        .arg(
            Arg::new("ALL")
                .short('a')
                .long("all")
                .help("Generate playlists for all systems")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let systems = prompt_for_systems(
        connection,
        Some(REDUMP_SYSTEM_URL),
        false,
        false,
        matches.get_flag("ALL"),
    )
    .await?;
    for system in systems {
        print_header(progress_bar, &format!("Processing \"{}\"", system.name));
        process_system(connection, progress_bar, &system).await?;
        print_separator(progress_bar);
    }
    Ok(())
}

async fn process_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
) -> Result<()> {
    let mut grouped_games: HashMap<String, Vec<Game>> = HashMap::new();
    find_games_by_system_id(connection, system.id)
        .await
        .into_iter()
        .filter(|game| DISC_REGEX.is_match(&game.name))
        .for_each(|game| {
            let playlist_name = format!("{}.{}", DISC_REGEX.replace(&game.name, ""), M3U_EXTENSION);
            let group = grouped_games.entry(playlist_name).or_default();
            group.push(game);
        });

    for (playlist_name, games) in grouped_games.into_iter() {
        if games
            .iter()
            .any(|game| game.completion != Completion::Full as i64)
        {
            continue;
        }

        let roms = find_roms_with_romfile_by_game_ids(
            connection,
            games
                .iter()
                .map(|game| game.id)
                .collect::<Vec<i64>>()
                .as_slice(),
        )
        .await;
        let romfiles = find_romfiles_by_ids(
            connection,
            roms.iter()
                .map(|rom| rom.romfile_id.unwrap())
                .collect::<Vec<i64>>()
                .as_slice(),
        )
        .await;

        let mut existing_romfiles: Vec<&Romfile> = vec![];

        for extension in [
            CHD_EXTENSION,
            CSO_EXTENSION,
            CUE_EXTENSION,
            ISO_EXTENSION,
            RVZ_EXTENSION,
        ] {
            existing_romfiles = romfiles
                .iter()
                .filter(|romfile| romfile.path.ends_with(extension))
                .collect();
            if !existing_romfiles.is_empty() {
                break;
            }
        }

        if existing_romfiles.is_empty() {
            continue;
        }

        let mut playlist_path = existing_romfiles
            .first()
            .unwrap()
            .as_common(connection)
            .await?
            .path;
        playlist_path.set_file_name(&playlist_name);
        let playlist_file = File::create(&playlist_path)
            .await
            .expect("Failed to create M3U file");
        let mut writer = BufWriter::new(playlist_file);

        print_action(progress_bar, &format!("Creating \"{}\"", playlist_name));

        for romfile in existing_romfiles {
            // romfile.path is database text, so its file name is valid UTF-8
            writer
                .write_all(
                    format!(
                        "{}\n",
                        Path::new(&romfile.path)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                    .as_bytes(),
                )
                .await
                .expect("Failed to write to M3U file");
        }
        writer.flush().await.expect("Failed to write to M3U file");

        // the path comes from the database and a game name, so it is text
        let playlist_path_str = playlist_path.to_str().with_context(|| {
            format!(
                "Playlist path \"{}\" is not valid UTF-8",
                playlist_path.display()
            )
        })?;
        let playlist_id = match find_romfile_by_path(connection, playlist_path_str).await {
            Some(playlist) => {
                playlist
                    .as_common(connection)
                    .await?
                    .update(connection, progress_bar, playlist.id)
                    .await?;
                if playlist.path != playlist_path_str {
                    remove_file(progress_bar, &playlist.path, true).await?;
                }
                playlist.id
            }
            None => {
                CommonRomfile::from_path(&playlist_path)?
                    .create(
                        connection,
                        progress_bar,
                        RomfileType::Playlist,
                        Some(system.id),
                    )
                    .await?
            }
        };
        for game in games {
            update_game_playlist(connection, game.id, Some(playlist_id)).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
